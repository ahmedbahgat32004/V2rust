package com.v2rust.client;

import android.content.Context;
import io.nekohasekai.libbox.CommandServer;
import io.nekohasekai.libbox.CommandServerHandler;
import io.nekohasekai.libbox.ConnectionEvents;
import io.nekohasekai.libbox.Libbox;
import io.nekohasekai.libbox.OverrideOptions;
import io.nekohasekai.libbox.StringIterator;
import io.nekohasekai.libbox.SystemProxyStatus;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.ServerSocket;
import java.net.Socket;

/**
 * Times one server through the core. A temporary socks instance listens on loopback and the
 * TCP connect through it measures the real round trip through the proxy outbound.
 */
public final class LatencyProbe {
    public static final int RUNNING = -3;
    public static final int REFUSED = -2;
    public static final int FAILED = -1;

    private LatencyProbe() { }

    private static int freePort() {
        ServerSocket socket = null;
        try {
            socket = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"));
            return socket.getLocalPort();
        } catch (Exception e) {
            return 0;
        } finally {
            try { if (socket != null) socket.close(); } catch (Exception ignored) { }
        }
    }

    public static int measure(Context ctx, String link) {
        int port = freePort();
        if (port == 0) return FAILED;
        CommandServer server = null;
        Socket socket = null;
        try {
            MobileVpn.ensureSetup(ctx);
            String config = Builder.buildProxy(Config.parse(link), port);
            Libbox.checkConfig(config);
            server = Libbox.newCommandServer(new Silent(), new Platform(ctx, null));
            server.start();
            server.startOrReloadService(config, new OverrideOptions());
            Proxy proxy = new Proxy(Proxy.Type.SOCKS, new InetSocketAddress("127.0.0.1", port));
            int best = FAILED;
            for (int attempt = 0; attempt < 3; attempt++) {
                long started = System.nanoTime();
                socket = new Socket(proxy);
                // Resolved by the proxy, so the measurement is the tunnel's own round trip.
                socket.connect(InetSocketAddress.createUnresolved("www.gstatic.com", 80), 6000);
                int elapsed = (int) ((System.nanoTime() - started) / 1000000L);
                socket.close();
                socket = null;
                if (best < 0 || elapsed < best) best = elapsed;
            }
            return best;
        } catch (Throwable t) {
            return FAILED;
        } finally {
            try { if (socket != null) socket.close(); } catch (Exception ignored) { }
            if (server != null) {
                try { server.closeService(); } catch (Throwable ignored) { }
                try { server.close(); } catch (Throwable ignored) { }
            }
        }
    }

    private static final class Silent implements CommandServerHandler {
        @Override public int connectSSHAgent() { return -1; }
        @Override public SystemProxyStatus getSystemProxyStatus() { return new SystemProxyStatus(); }
        @Override public void serviceReload() { }
        @Override public void serviceStop() { }
        @Override public void setSystemProxyEnabled(boolean enabled) { }
        @Override public void triggerNativeCrash() { }
        @Override public void writeDebugMessage(String message) { }
    }
}
