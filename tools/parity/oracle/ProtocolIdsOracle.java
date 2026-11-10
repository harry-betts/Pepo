import java.io.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.status.StatusProtocols;
import net.minecraft.server.Bootstrap;

/** Lists every packet of every (state, direction): "<dir> <state> <id> <packet identifier>". */
public class ProtocolIdsOracle {
    static PrintStream out;
    static void dump(ProtocolInfo.DetailsProvider p) {
        ProtocolInfo.Details d = p.details();
        List<String> lines = new ArrayList<>();
        d.listPackets((type, id) -> lines.add(String.format("%s %s %05d %s", d.flow().id(), d.id().id(), id, type.id())));
        Collections.sort(lines);
        lines.forEach(out::println);
    }
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        dump(HandshakeProtocols.SERVERBOUND_TEMPLATE);
        dump(StatusProtocols.SERVERBOUND_TEMPLATE);
        dump(StatusProtocols.CLIENTBOUND_TEMPLATE);
        dump(LoginProtocols.SERVERBOUND_TEMPLATE);
        dump(LoginProtocols.CLIENTBOUND_TEMPLATE);
        dump(ConfigurationProtocols.SERVERBOUND_TEMPLATE);
        dump(ConfigurationProtocols.CLIENTBOUND_TEMPLATE);
        dump(GameProtocols.SERVERBOUND_TEMPLATE);
        dump(GameProtocols.CLIENTBOUND_TEMPLATE);
        out.flush();
    }
}
