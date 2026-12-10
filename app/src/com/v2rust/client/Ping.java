package com.v2rust.client;

import android.content.Context;

import java.io.IOException;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.ServerSocket;
import java.net.URL;
import java.util.concurrent.atomic.AtomicBoolean;

import javax.net.ssl.SSLException;

import io.nekohasekai.libbox.CommandServer;
import io.nekohasekai.libbox.CommandServerHandler;
import io.nekohasekai.libbox.Libbox;
import io.nekohasekai.libbox.SystemProxyStatus;

/**
 * Times a real HTTPS request to Google through the server. The TLS is from the phone
 * to Google, so a plain ws server on port 80 measures the same way.
 */
public final class Ping {

    public static final String TARGET = "https://www.google.com/generate_204";
    private static final int FLOOR_MS = 5;
    private static final AtomicBoolean RUNNING = new AtomicBoolean(false);

    public interface Done {
        void onResult(String text, boolean ok);
    }

    private static final class Stub implements CommandServerHandler {
        @Override public int connectSSHAgent() { return -1; }
        @Override public SystemProxyStatus getSystemProxyStatus() { return new SystemProxyStatus(); }
        @Override public void serviceReload() { }
        @Override public void serviceStop() { }
        @Override public void setSystemProxyEnabled(boolean enabled) { }
        @Override public void triggerNativeCrash() { }
        @Override public void writeDebugMessage(String message) { }
    }

    /** Through the tunnel when it is up, otherwise through a temporary core on loopback. */
    public static void run(final Context ctx, final Config.Server s, final boolean throughTunnel, final Done done) {
        if (!RUNNING.compareAndSet(false, true)) {
            done.onResult("busy", false);
            return;
        }
        new Thread(new Runnable() {
            @Override public void run() {
                String text;
                boolean ok = false;
                CommandServer temp = null;
                try {
                    int ms;
                    if (throughTunnel) {
                        ms = probe(null);
                    } else {
                        int port = freePort();
                        temp = Libbox.newCommandServer(new Stub(), new Platform(ctx, null));
                        temp.start();
                        temp.startOrReloadService(Builder.buildProxy(s, port), null);
                        Proxy proxy = new Proxy(Proxy.Type.SOCKS, new InetSocketAddress("127.0.0.1", port));
                        ms = probe(proxy);
                    }
                    text = ms + " ms";
                    ok = true;
                } catch (SSLException e) {
                    text = "tls: " + shortMessage(e);
                } catch (java.net.SocketTimeoutException e) {
                    text = "timeout";
                } catch (IOException e) {
                    String m = shortMessage(e);
                    text = m.contains("timed out") ? "timeout" : "failed: " + m;
                } catch (Throwable t) {
                    text = "failed: " + CoreService.describe(t);
                } finally {
                    if (temp != null) {
                        try { temp.closeService(); } catch (Throwable ignored) { }
                        try { temp.close(); } catch (Throwable ignored) { }
                    }
                    RUNNING.set(false);
                }
                done.onResult(text, ok);
            }
        }, "ping").start();
    }

    private static String shortMessage(Throwable t) {
        String m = t.getMessage();
        if (m == null || m.isEmpty()) m = t.getClass().getSimpleName();
        int nl = m.indexOf('\n');
        return nl > 0 ? m.substring(0, nl) : m;
    }

    private static int freePort() throws IOException {
        ServerSocket ss = new ServerSocket(0);
        int p = ss.getLocalPort();
        ss.close();
        return p;
    }

    private static int probe(Proxy proxy) throws IOException {
        URL url = new URL(TARGET);
        long start = System.nanoTime();
        HttpURLConnection c = (HttpURLConnection) (proxy == null ? url.openConnection() : url.openConnection(proxy));
        c.setConnectTimeout(12000);
        c.setReadTimeout(12000);
        c.setInstanceFollowRedirects(false);
        c.setRequestProperty("User-Agent", "v2rust");
        c.setRequestProperty("Cache-Control", "no-cache");
        try {
            int code = c.getResponseCode();
            long ms = (System.nanoTime() - start) / 1000000L;
            if (code != 204 && code != 200) throw new IOException("HTTP " + code);
            return (int) Math.max(FLOOR_MS, ms);
        } finally {
            c.disconnect();
        }
    }
}
