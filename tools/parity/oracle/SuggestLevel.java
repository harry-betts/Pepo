/** ServerLevel allocated without a constructor for CommandSuggestOracle: only what argument suggestions read. */
public class SuggestLevel extends net.minecraft.server.level.ServerLevel {
    public net.minecraft.core.Holder<net.minecraft.world.level.dimension.DimensionType> dimensionType;
    private SuggestLevel() { super(null, null, null, null, null, null, false, 0L, null, false); }
    @Override public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS; }
    @Override public net.minecraft.core.Holder<net.minecraft.world.level.dimension.DimensionType> dimensionTypeRegistration() { return dimensionType; }
}
