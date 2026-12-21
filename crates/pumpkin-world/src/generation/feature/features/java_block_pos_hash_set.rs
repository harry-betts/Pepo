//! A port of `OpenJDK` `java.util.HashSet<BlockPos>` (i.e. `java.util.HashMap`) that reproduces
//! its iteration order exactly, including treeified bins.
//!
//! Modelled `HashMap` behaviour (JDK 21/25 source semantics):
//! - `hash()` spreading (`h ^ (h >>> 16)`) of `Vec3i.hashCode` (`(y + z * 31) * 31 + x`;
//!   `BlockPos` does not override it), default capacity 16 / load factor 0.75, lazy table.
//! - `putVal`: append to the chain tail; when the chain already had >= 8 nodes `treeifyBin` runs,
//!   which only `resize()`s while the table is shorter than `MIN_TREEIFY_CAPACITY` (64) - the usual
//!   `++size > threshold` resize still follows, so one insert can resize twice.
//! - `TreeNode` bins: `treeify`, `putTreeVal` (the new node is linked right after its tree parent in
//!   `next` order), `balanceInsertion`, `rotateLeft/Right`, `moveRootToFront`.
//! - `resize` lo/hi splitting, `TreeNode.split` with `untreeify` (<= 6 nodes) / re-`treeify`
//!   (only when both halves are non-empty).
//! - [`JavaBlockPosHashSet::pop_first`] is `it = set.iterator(); it.next(); it.remove()` (what
//!   `TreeFeature.updateLeaves` does). `HashIterator.remove` calls
//!   `removeNode(hash, key, null, false, movable = false)`, so for tree bins `removeTreeNode`
//!   unlinks the node and rebalances (`balanceDeletion`) but never untreeifies and never moves the
//!   root to the front. The tree shape still matters for later `putTreeVal`s, so it is ported.
//!
//! Tree ordering: nodes are ordered by (signed) spread hash. `BlockPos` itself declares no
//! interfaces (only its superclass `Vec3i` implements `Comparable<Vec3i>`), so
//! `HashMap.comparableClassFor(BlockPos)` is `null` and equal hashes fall through to
//! `tieBreakOrder`, which compares `System.identityHashCode` - i.e. vanilla is nondeterministic
//! there. That needs two distinct positions with the same `hashCode` in one tree bin (e.g. offsets
//! `(31, -1, 0)` or `(0, -31, 1)` in a bin of 9+ colliding entries), which does not happen for
//! ordinary feature-sized shapes; we deterministically pick `-1` (go left). Plain chains with equal
//! hashes are deterministic and exact.

use std::ops::{Index, IndexMut};

use pumpkin_util::math::position::BlockPos;

const NIL: u32 = u32::MAX;
const DEFAULT_CAPACITY: usize = 16;
const TREEIFY_THRESHOLD: usize = 8;
const UNTREEIFY_THRESHOLD: usize = 6;
const MIN_TREEIFY_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Node {
    pos: BlockPos,
    hash: i32,
    next: u32,
}

#[derive(Clone, Copy, Debug)]
struct TreeLinks {
    parent: u32,
    left: u32,
    right: u32,
    prev: u32,
    red: bool,
}

const EMPTY_LINKS: TreeLinks = TreeLinks {
    parent: NIL,
    left: NIL,
    right: NIL,
    prev: NIL,
    red: false,
};

#[derive(Clone, Debug, Default)]
struct Nodes(Vec<Node>);

impl Index<u32> for Nodes {
    type Output = Node;
    fn index(&self, i: u32) -> &Node {
        &self.0[i as usize]
    }
}

impl IndexMut<u32> for Nodes {
    fn index_mut(&mut self, i: u32) -> &mut Node {
        &mut self.0[i as usize]
    }
}

/// Tree links, parallel to `Nodes`; stays empty until the first bin is treeified.
#[derive(Clone, Debug, Default)]
struct Links(Vec<TreeLinks>);

impl Index<u32> for Links {
    type Output = TreeLinks;
    fn index(&self, i: u32) -> &TreeLinks {
        &self.0[i as usize]
    }
}

impl IndexMut<u32> for Links {
    fn index_mut(&mut self, i: u32) -> &mut TreeLinks {
        &mut self.0[i as usize]
    }
}

impl Links {
    fn is_red(&self, i: u32) -> bool {
        i != NIL && self[i].red
    }

    /// `removeTreeNode`'s "too small" check (only used when `movable`).
    fn too_small(&self, root: u32) -> bool {
        let rl = self[root].left;
        self[root].right == NIL || rl == NIL || self[rl].left == NIL
    }

    fn root_of(&self, mut x: u32) -> u32 {
        while self[x].parent != NIL {
            x = self[x].parent;
        }
        x
    }

    fn rotate_left(&mut self, mut root: u32, p: u32) -> u32 {
        if p != NIL {
            let r = self[p].right;
            if r != NIL {
                let rl = self[r].left;
                self[p].right = rl;
                if rl != NIL {
                    self[rl].parent = p;
                }
                let pp = self[p].parent;
                self[r].parent = pp;
                if pp == NIL {
                    root = r;
                    self[r].red = false;
                } else if self[pp].left == p {
                    self[pp].left = r;
                } else {
                    self[pp].right = r;
                }
                self[r].left = p;
                self[p].parent = r;
            }
        }
        root
    }

    fn rotate_right(&mut self, mut root: u32, p: u32) -> u32 {
        if p != NIL {
            let l = self[p].left;
            if l != NIL {
                let lr = self[l].right;
                self[p].left = lr;
                if lr != NIL {
                    self[lr].parent = p;
                }
                let pp = self[p].parent;
                self[l].parent = pp;
                if pp == NIL {
                    root = l;
                    self[l].red = false;
                } else if self[pp].right == p {
                    self[pp].right = l;
                } else {
                    self[pp].left = l;
                }
                self[l].right = p;
                self[p].parent = l;
            }
        }
        root
    }

    fn balance_insertion(&mut self, mut root: u32, mut x: u32) -> u32 {
        self[x].red = true;
        loop {
            let mut xp = self[x].parent;
            if xp == NIL {
                self[x].red = false;
                return x;
            }
            if !self[xp].red {
                return root;
            }
            let mut xpp = self[xp].parent;
            if xpp == NIL {
                return root;
            }
            let xppl = self[xpp].left;
            if xp == xppl {
                let xppr = self[xpp].right;
                if self.is_red(xppr) {
                    self[xppr].red = false;
                    self[xp].red = false;
                    self[xpp].red = true;
                    x = xpp;
                } else {
                    if x == self[xp].right {
                        x = xp;
                        root = self.rotate_left(root, x);
                        xp = self[x].parent;
                        xpp = if xp == NIL { NIL } else { self[xp].parent };
                    }
                    if xp != NIL {
                        self[xp].red = false;
                        if xpp != NIL {
                            self[xpp].red = true;
                            root = self.rotate_right(root, xpp);
                        }
                    }
                }
            } else if self.is_red(xppl) {
                self[xppl].red = false;
                self[xp].red = false;
                self[xpp].red = true;
                x = xpp;
            } else {
                if x == self[xp].left {
                    x = xp;
                    root = self.rotate_right(root, x);
                    xp = self[x].parent;
                    xpp = if xp == NIL { NIL } else { self[xp].parent };
                }
                if xp != NIL {
                    self[xp].red = false;
                    if xpp != NIL {
                        self[xpp].red = true;
                        root = self.rotate_left(root, xpp);
                    }
                }
            }
        }
    }

    fn balance_deletion(&mut self, mut root: u32, mut x: u32) -> u32 {
        loop {
            if x == NIL || x == root {
                return root;
            }
            let mut xp = self[x].parent;
            if xp == NIL {
                self[x].red = false;
                return x;
            }
            if self[x].red {
                self[x].red = false;
                return root;
            }
            let xpl = self[xp].left;
            if xpl == x {
                let mut xpr = self[xp].right;
                if self.is_red(xpr) {
                    self[xpr].red = false;
                    self[xp].red = true;
                    root = self.rotate_left(root, xp);
                    xp = self[x].parent;
                    xpr = if xp == NIL { NIL } else { self[xp].right };
                }
                if xpr == NIL {
                    x = xp;
                } else {
                    let sl = self[xpr].left;
                    let sr = self[xpr].right;
                    if !self.is_red(sr) && !self.is_red(sl) {
                        self[xpr].red = true;
                        x = xp;
                    } else {
                        if !self.is_red(sr) {
                            if sl != NIL {
                                self[sl].red = false;
                            }
                            self[xpr].red = true;
                            root = self.rotate_right(root, xpr);
                            xp = self[x].parent;
                            xpr = if xp == NIL { NIL } else { self[xp].right };
                        }
                        if xpr != NIL {
                            self[xpr].red = xp != NIL && self[xp].red;
                            let sr = self[xpr].right;
                            if sr != NIL {
                                self[sr].red = false;
                            }
                        }
                        if xp != NIL {
                            self[xp].red = false;
                            root = self.rotate_left(root, xp);
                        }
                        x = root;
                    }
                }
            } else {
                let mut xpl = xpl;
                if self.is_red(xpl) {
                    self[xpl].red = false;
                    self[xp].red = true;
                    root = self.rotate_right(root, xp);
                    xp = self[x].parent;
                    xpl = if xp == NIL { NIL } else { self[xp].left };
                }
                if xpl == NIL {
                    x = xp;
                } else {
                    let sl = self[xpl].left;
                    let sr = self[xpl].right;
                    if !self.is_red(sl) && !self.is_red(sr) {
                        self[xpl].red = true;
                        x = xp;
                    } else {
                        if !self.is_red(sl) {
                            if sr != NIL {
                                self[sr].red = false;
                            }
                            self[xpl].red = true;
                            root = self.rotate_left(root, xpl);
                            xp = self[x].parent;
                            xpl = if xp == NIL { NIL } else { self[xp].left };
                        }
                        if xpl != NIL {
                            self[xpl].red = xp != NIL && self[xp].red;
                            let sl = self[xpl].left;
                            if sl != NIL {
                                self[sl].red = false;
                            }
                        }
                        if xp != NIL {
                            self[xp].red = false;
                            root = self.rotate_right(root, xp);
                        }
                        x = root;
                    }
                }
            }
        }
    }
}

/// A hash set of [`BlockPos`] that preserves `OpenJDK` `java.util.HashSet<BlockPos>` iteration
/// order (see the module docs for what is modelled).
#[derive(Clone, Debug)]
pub struct JavaBlockPosHashSet {
    /// Bin heads (`NIL` = empty); empty until the first insert, like Java's lazy table.
    table: Vec<u32>,
    /// Which bins hold `TreeNode`s; empty until the first bin is treeified.
    tree_bins: Vec<bool>,
    nodes: Nodes,
    links: Links,
    /// Free-list head of removed node slots (linked through `next`).
    free: u32,
    len: usize,
    threshold: usize,
    /// No bin below this index is non-empty.
    first_bin_hint: usize,
}

impl Default for JavaBlockPosHashSet {
    fn default() -> Self {
        Self::new()
    }
}

impl JavaBlockPosHashSet {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            table: Vec::new(),
            tree_bins: Vec::new(),
            nodes: Nodes(Vec::new()),
            links: Links(Vec::new()),
            free: NIL,
            len: 0,
            threshold: 0,
            first_bin_hint: 0,
        }
    }

    const fn hash(pos: BlockPos) -> i32 {
        let h = pos
            .0
            .y
            .wrapping_add(pos.0.z.wrapping_mul(31))
            .wrapping_mul(31)
            .wrapping_add(pos.0.x);
        h ^ ((h as u32 >> 16) as i32)
    }

    #[inline]
    const fn bin_of(hash: i32, cap: usize) -> usize {
        (hash as u32 as usize) & (cap - 1)
    }

    #[inline]
    fn is_tree_bin(&self, bin: usize) -> bool {
        !self.tree_bins.is_empty() && self.tree_bins[bin]
    }

    fn set_tree_bin(&mut self, bin: usize, tree: bool) {
        if self.tree_bins.is_empty() {
            if !tree {
                return;
            }
            self.tree_bins = vec![false; self.table.len()];
        }
        self.tree_bins[bin] = tree;
    }

    #[expect(
        clippy::expect_used,
        reason = "more than u32::MAX nodes cannot exist in memory"
    )]
    fn alloc(&mut self, hash: i32, pos: BlockPos, next: u32) -> u32 {
        let node = Node { pos, hash, next };
        if self.free == NIL {
            let i = u32::try_from(self.nodes.0.len()).expect("JavaBlockPosHashSet too large");
            self.nodes.0.push(node);
            if !self.links.0.is_empty() {
                self.links.0.push(EMPTY_LINKS);
            }
            i
        } else {
            let i = self.free;
            self.free = self.nodes[i].next;
            self.nodes[i] = node;
            if !self.links.0.is_empty() {
                self.links[i] = EMPTY_LINKS;
            }
            i
        }
    }

    fn release(&mut self, i: u32) {
        self.nodes[i].next = self.free;
        self.free = i;
    }

    /// `HashSet.add` / `HashMap.putVal`.
    pub fn insert(&mut self, pos: BlockPos) -> bool {
        if self.table.is_empty() {
            self.table = vec![NIL; DEFAULT_CAPACITY];
            self.threshold = DEFAULT_CAPACITY * 3 / 4;
        }
        let hash = Self::hash(pos);
        let bin = Self::bin_of(hash, self.table.len());
        let head = self.table[bin];
        if head == NIL {
            let x = self.alloc(hash, pos, NIL);
            self.table[bin] = x;
            if self.is_tree_bin(bin) {
                self.tree_bins[bin] = false;
            }
        } else {
            // Duplicate check over the whole bin (tree bins keep every node in `next` order too;
            // `putTreeVal`'s `find` has no side effects, so this is equivalent).
            let mut p = head;
            let mut count = 1usize;
            loop {
                let node = &self.nodes[p];
                if node.hash == hash && node.pos == pos {
                    return false;
                }
                if node.next == NIL {
                    break;
                }
                p = node.next;
                count += 1;
            }
            if self.is_tree_bin(bin) {
                self.put_tree_val(bin, hash, pos);
            } else {
                let x = self.alloc(hash, pos, NIL);
                self.nodes[p].next = x;
                // binCount == count - 1 when appending.
                if count > TREEIFY_THRESHOLD - 1 {
                    self.first_bin_hint = self.first_bin_hint.min(bin);
                    self.treeify_bin(hash);
                }
            }
        }
        self.first_bin_hint = self.first_bin_hint.min(bin);
        self.len += 1;
        if self.len > self.threshold {
            self.resize();
        }
        true
    }

    #[must_use]
    pub fn contains(&self, pos: &BlockPos) -> bool {
        if self.table.is_empty() {
            return false;
        }
        let hash = Self::hash(*pos);
        let mut p = self.table[Self::bin_of(hash, self.table.len())];
        while p != NIL {
            let node = &self.nodes[p];
            if node.hash == hash && node.pos == *pos {
                return true;
            }
            p = node.next;
        }
        false
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `Iterator it = set.iterator(); it.next(); it.remove();` - removes and returns the first
    /// element in iteration order.
    pub fn pop_first(&mut self) -> Option<BlockPos> {
        if self.len == 0 {
            return None;
        }
        let mut bin = self.first_bin_hint;
        while self.table[bin] == NIL {
            bin += 1;
        }
        self.first_bin_hint = bin;
        let p = self.table[bin];
        let pos = self.nodes[p].pos;
        if self.is_tree_bin(bin) {
            self.remove_tree_node(bin, p, false);
            if self.table[bin] == NIL {
                self.tree_bins[bin] = false;
            }
        } else {
            self.table[bin] = self.nodes[p].next;
        }
        self.release(p);
        self.len -= 1;
        Some(pos)
    }

    #[must_use]
    pub const fn iter(&self) -> Iter<'_> {
        Iter {
            set: self,
            bin: 0,
            cur: NIL,
            remaining: self.len,
        }
    }

    #[must_use]
    pub fn into_vec(self) -> Vec<BlockPos> {
        self.iter().copied().collect()
    }

    /// `HashMap.treeifyBin`.
    fn treeify_bin(&mut self, hash: i32) {
        let n = self.table.len();
        if n < MIN_TREEIFY_CAPACITY {
            self.resize();
            return;
        }
        let bin = Self::bin_of(hash, n);
        let head = self.table[bin];
        if head == NIL {
            return;
        }
        if self.links.0.len() < self.nodes.0.len() {
            self.links.0.resize(self.nodes.0.len(), EMPTY_LINKS);
        }
        let mut prev = NIL;
        let mut e = head;
        while e != NIL {
            self.links[e] = EMPTY_LINKS;
            self.links[e].prev = prev;
            prev = e;
            e = self.nodes[e].next;
        }
        self.set_tree_bin(bin, true);
        self.treeify(bin, head);
    }

    /// `TreeNode.treeify` for the bin starting at `head` (already in `next`/`prev` order).
    fn treeify(&mut self, bin: usize, head: u32) {
        let mut root = NIL;
        let mut x = head;
        while x != NIL {
            let next = self.nodes[x].next;
            self.links[x].left = NIL;
            self.links[x].right = NIL;
            if root == NIL {
                self.links[x].parent = NIL;
                self.links[x].red = false;
                root = x;
            } else {
                let h = self.nodes[x].hash;
                let mut p = root;
                loop {
                    // ph > h -> -1; ph < h -> 1; equal -> tieBreakOrder (taken as -1).
                    let go_left = self.nodes[p].hash >= h;
                    let child = if go_left {
                        self.links[p].left
                    } else {
                        self.links[p].right
                    };
                    if child == NIL {
                        self.links[x].parent = p;
                        if go_left {
                            self.links[p].left = x;
                        } else {
                            self.links[p].right = x;
                        }
                        root = self.links.balance_insertion(root, x);
                        break;
                    }
                    p = child;
                }
            }
            x = next;
        }
        self.move_root_to_front(bin, root);
    }

    /// `TreeNode.moveRootToFront`.
    fn move_root_to_front(&mut self, bin: usize, root: u32) {
        if root == NIL {
            return;
        }
        let first = self.table[bin];
        if root != first {
            self.table[bin] = root;
            let rp = self.links[root].prev;
            let rn = self.nodes[root].next;
            if rn != NIL {
                self.links[rn].prev = rp;
            }
            if rp != NIL {
                self.nodes[rp].next = rn;
            }
            if first != NIL {
                self.links[first].prev = root;
            }
            self.nodes[root].next = first;
            self.links[root].prev = NIL;
        }
    }

    /// `TreeNode.putTreeVal` for a key known to be absent.
    fn put_tree_val(&mut self, bin: usize, h: i32, pos: BlockPos) {
        let first = self.table[bin];
        let root = if self.links[first].parent == NIL {
            first
        } else {
            self.links.root_of(first)
        };
        let mut p = root;
        loop {
            let go_left = self.nodes[p].hash >= h;
            let child = if go_left {
                self.links[p].left
            } else {
                self.links[p].right
            };
            if child == NIL {
                let xp = p;
                let xpn = self.nodes[xp].next;
                let x = self.alloc(h, pos, xpn);
                if go_left {
                    self.links[xp].left = x;
                } else {
                    self.links[xp].right = x;
                }
                self.nodes[xp].next = x;
                self.links[x].parent = xp;
                self.links[x].prev = xp;
                if xpn != NIL {
                    self.links[xpn].prev = x;
                }
                let r = self.links.balance_insertion(root, x);
                self.move_root_to_front(bin, r);
                return;
            }
            p = child;
        }
    }

    /// `TreeNode.removeTreeNode`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn remove_tree_node(&mut self, index: usize, p: u32, movable: bool) {
        let mut root = self.table[index];
        let succ = self.nodes[p].next;
        let pred = self.links[p].prev;
        let first = if pred == NIL {
            self.table[index] = succ;
            succ
        } else {
            self.nodes[pred].next = succ;
            self.table[index]
        };
        if succ != NIL {
            self.links[succ].prev = pred;
        }
        if first == NIL {
            return;
        }
        if self.links[root].parent != NIL {
            root = self.links.root_of(root);
        }
        if movable && self.links.too_small(root) {
            // too small: untreeify (plain nodes, same `next` order)
            self.tree_bins[index] = false;
            return;
        }
        let lk = &mut self.links;
        let pl = lk[p].left;
        let pr = lk[p].right;

        let replacement = if pl != NIL && pr != NIL {
            let mut s = pr;
            while lk[s].left != NIL {
                s = lk[s].left;
            }
            let c = lk[s].red;
            lk[s].red = lk[p].red;
            lk[p].red = c;
            let sr = lk[s].right;
            let pp = lk[p].parent;
            if s == pr {
                lk[p].parent = s;
                lk[s].right = p;
            } else {
                let sp = lk[s].parent;
                lk[p].parent = sp;
                if sp != NIL {
                    if s == lk[sp].left {
                        lk[sp].left = p;
                    } else {
                        lk[sp].right = p;
                    }
                }
                lk[s].right = pr;
                if pr != NIL {
                    lk[pr].parent = s;
                }
            }
            lk[p].left = NIL;
            lk[p].right = sr;
            if sr != NIL {
                lk[sr].parent = p;
            }
            lk[s].left = pl;
            if pl != NIL {
                lk[pl].parent = s;
            }
            lk[s].parent = pp;
            if pp == NIL {
                root = s;
            } else if p == lk[pp].left {
                lk[pp].left = s;
            } else {
                lk[pp].right = s;
            }
            if sr == NIL { p } else { sr }
        } else if pl != NIL {
            pl
        } else if pr != NIL {
            pr
        } else {
            p
        };
        if replacement != p {
            let pp = lk[p].parent;
            lk[replacement].parent = pp;
            if pp == NIL {
                root = replacement;
                lk[replacement].red = false;
            } else if p == lk[pp].left {
                lk[pp].left = replacement;
            } else {
                lk[pp].right = replacement;
            }
            lk[p].left = NIL;
            lk[p].right = NIL;
            lk[p].parent = NIL;
        }
        let r = if lk[p].red {
            root
        } else {
            lk.balance_deletion(root, replacement)
        };
        if replacement == p {
            let pp = lk[p].parent;
            lk[p].parent = NIL;
            if pp != NIL {
                if p == lk[pp].left {
                    lk[pp].left = NIL;
                } else if p == lk[pp].right {
                    lk[pp].right = NIL;
                }
            }
        }
        if movable {
            self.move_root_to_front(index, r);
        }
    }

    /// `HashMap.resize` (table always exists and is >= 16 here).
    fn resize(&mut self) {
        let old_cap = self.table.len();
        let new_cap = old_cap << 1;
        self.threshold <<= 1;
        let old_table = std::mem::replace(&mut self.table, vec![NIL; new_cap]);
        let old_tree = std::mem::take(&mut self.tree_bins);
        if !old_tree.is_empty() {
            self.tree_bins = vec![false; new_cap];
        }
        for (j, &e) in old_table.iter().enumerate() {
            if e == NIL {
                continue;
            }
            let is_tree = !old_tree.is_empty() && old_tree[j];
            if self.nodes[e].next == NIL {
                let b = Self::bin_of(self.nodes[e].hash, new_cap);
                self.table[b] = e;
                if is_tree {
                    self.tree_bins[b] = true;
                }
            } else if is_tree {
                self.split(j, old_cap, e);
            } else {
                let (mut lo_head, mut lo_tail, mut hi_head, mut hi_tail) = (NIL, NIL, NIL, NIL);
                let mut e = e;
                while e != NIL {
                    let next = self.nodes[e].next;
                    if (self.nodes[e].hash as u32 as usize) & old_cap == 0 {
                        if lo_tail == NIL {
                            lo_head = e;
                        } else {
                            self.nodes[lo_tail].next = e;
                        }
                        lo_tail = e;
                    } else {
                        if hi_tail == NIL {
                            hi_head = e;
                        } else {
                            self.nodes[hi_tail].next = e;
                        }
                        hi_tail = e;
                    }
                    e = next;
                }
                if lo_tail != NIL {
                    self.nodes[lo_tail].next = NIL;
                    self.table[j] = lo_head;
                }
                if hi_tail != NIL {
                    self.nodes[hi_tail].next = NIL;
                    self.table[j + old_cap] = hi_head;
                }
            }
        }
        self.first_bin_hint = 0;
    }

    /// `TreeNode.split`.
    fn split(&mut self, index: usize, bit: usize, head: u32) {
        let (mut lo_head, mut lo_tail, mut hi_head, mut hi_tail) = (NIL, NIL, NIL, NIL);
        let (mut lc, mut hc) = (0usize, 0usize);
        let mut e = head;
        while e != NIL {
            let next = self.nodes[e].next;
            self.nodes[e].next = NIL;
            if (self.nodes[e].hash as u32 as usize) & bit == 0 {
                self.links[e].prev = lo_tail;
                if lo_tail == NIL {
                    lo_head = e;
                } else {
                    self.nodes[lo_tail].next = e;
                }
                lo_tail = e;
                lc += 1;
            } else {
                self.links[e].prev = hi_tail;
                if hi_tail == NIL {
                    hi_head = e;
                } else {
                    self.nodes[hi_tail].next = e;
                }
                hi_tail = e;
                hc += 1;
            }
            e = next;
        }
        if lo_head != NIL {
            self.table[index] = lo_head;
            if lc <= UNTREEIFY_THRESHOLD {
                self.tree_bins[index] = false;
            } else {
                self.tree_bins[index] = true;
                if hi_head != NIL {
                    self.treeify(index, lo_head);
                }
            }
        }
        if hi_head != NIL {
            self.table[index + bit] = hi_head;
            if hc <= UNTREEIFY_THRESHOLD {
                self.tree_bins[index + bit] = false;
            } else {
                self.tree_bins[index + bit] = true;
                if lo_head != NIL {
                    self.treeify(index + bit, hi_head);
                }
            }
        }
    }

    /// (table length, number of tree bins) - for tests against the Java oracle.
    #[cfg(test)]
    fn shape(&self) -> (usize, usize) {
        let trees = (0..self.table.len())
            .filter(|&b| self.table[b] != NIL && self.is_tree_bin(b))
            .count();
        (self.table.len(), trees)
    }
}

/// Iterator over a [`JavaBlockPosHashSet`] in Java iteration order.
#[derive(Clone, Debug)]
pub struct Iter<'a> {
    set: &'a JavaBlockPosHashSet,
    bin: usize,
    cur: u32,
    remaining: usize,
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a BlockPos;

    fn next(&mut self) -> Option<&'a BlockPos> {
        if self.remaining == 0 {
            return None;
        }
        while self.cur == NIL {
            self.cur = self.set.table[self.bin];
            self.bin += 1;
        }
        let node = &self.set.nodes[self.cur];
        self.cur = node.next;
        self.remaining -= 1;
        Some(&node.pos)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for Iter<'_> {}

impl FromIterator<BlockPos> for JavaBlockPosHashSet {
    fn from_iter<T: IntoIterator<Item = BlockPos>>(iter: T) -> Self {
        let mut set = Self::new();
        for pos in iter {
            set.insert(pos);
        }
        set
    }
}

impl<'a> IntoIterator for &'a JavaBlockPosHashSet {
    type Item = &'a BlockPos;
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl IntoIterator for JavaBlockPosHashSet {
    type Item = BlockPos;
    type IntoIter = std::vec::IntoIter<BlockPos>;

    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

#[cfg(test)]
mod tests;
