/** MinecraftServer allocated without a constructor: only getRecipeManager() is answered (CraftingMenu.slotChangedCraftingGrid). */
public class FakeServer extends net.minecraft.server.MinecraftServer {
    public net.minecraft.world.item.crafting.RecipeManager recipes;
    private FakeServer() { super(null, null, null, null, null, null, null, null, null, false, null, 0L); }
    @Override public net.minecraft.world.item.crafting.RecipeManager getRecipeManager() { return recipes; }
    @Override public net.minecraft.server.ReloadableServerRegistries.Holder reloadableRegistries() { return new net.minecraft.server.ReloadableServerRegistries.Holder(StationFixtures.provider); }
    @Override public int getMaxPlayers() { return 0; }
    @Override protected boolean initServer() { return false; }
    @Override public net.minecraft.server.permissions.LevelBasedPermissionSet operatorUserPermissions() { return null; }
    @Override public net.minecraft.server.permissions.PermissionSet getFunctionCompilationPermissions() { return null; }
    @Override public boolean shouldRconBroadcast() { return false; }
    @Override protected net.minecraft.util.debugchart.SampleLogger getTickTimeLogger() { return null; }
    @Override public boolean isTickTimeLoggingEnabled() { return false; }
    @Override public net.minecraft.SystemReport fillServerSystemReport(net.minecraft.SystemReport r) { return r; }
    @Override public boolean isDedicatedServer() { return true; }
    @Override public int getRateLimitPacketsPerSecond() { return 0; }
    @Override public int getCommandSpamThresholdSeconds() { return 0; }
    @Override public int getChatSpamThresholdSeconds() { return 0; }
    @Override public boolean useNativeTransport() { return false; }
    @Override public boolean isPublished() { return false; }
    @Override public boolean shouldInformAdmins() { return false; }
    @Override public boolean isSingleplayerOwner(net.minecraft.server.players.NameAndId id) { return false; }
}
