import sys, re, collections
sys.path.insert(0,'tools/parity'); sys.path.insert(0,'tools/parity/harnesses')
import lab, command_parse as c
lines=c.corpus()
p=lab.LOCAL/"corpus"/"command_parse.txt"; p.write_text("\n".join(lines)+"\n")
v=lab.run_oracle("CommandParseOracle", p, cache=True).split("\n")
pu=lab.run_probe("command_parse", p).split("\n")
pat=collections.Counter(); ex={}
for i,(l,a,b) in enumerate(zip(lines,v,pu)):
    if a!=b:
        na=a.split("|"); nb=b.split("|")
        kind=[]
        if na[0]!=nb[0]: kind.append("nodes")
        if na[1]!=nb[1]: kind.append("rem")
        if len(na)>2 and len(nb)>2 and na[2]!=nb[2]:
            ka=re.sub(r"@\d+","@N",na[2]); kb=re.sub(r"@\d+","@N",nb[2])
            if ka!=kb: kind.append("errkey: %s -> %s"%(ka.split(':')[-1][:40],kb.split(':')[-1][:40]))
            else: kind.append("errcursor")
        k="; ".join(kind)
        pat[k]+=1; ex.setdefault(k,(l,a,b))
for k,n in pat.most_common(40):
    l,a,b=ex[k]; print(n,k,"\n     e.g.",repr(l)[:90],"\n       V:",a[:120],"\n       P:",b[:120])
