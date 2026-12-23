package com.v2rust.client;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.VpnService;
import android.os.Build;
import android.os.ParcelFileDescriptor;

import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NetworkInterface;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import io.nekohasekai.libbox.BridgeOptions;
import io.nekohasekai.libbox.BridgeSession;
import io.nekohasekai.libbox.ConnectionOwner;
import io.nekohasekai.libbox.InterfaceUpdateListener;
import io.nekohasekai.libbox.Libbox;
import io.nekohasekai.libbox.LocalDNSTransport;
import io.nekohasekai.libbox.NeighborUpdateListener;
import io.nekohasekai.libbox.Notification;
import io.nekohasekai.libbox.PlatformInterface;
import io.nekohasekai.libbox.PlatformUser;
import io.nekohasekai.libbox.ShellSession;
import io.nekohasekai.libbox.StringIterator;
import io.nekohasekai.libbox.TunOptions;
import io.nekohasekai.libbox.WIFIState;

/** What libbox asks the platform for. Only the tun and the interface list do real work. */
public class Platform implements PlatformInterface {

    public static final class Strings implements StringIterator {
        private final List<String> items;
        private int i;

        public Strings(List<String> items) {
            this.items = items == null ? new ArrayList<String>() : items;
        }

        @Override public boolean hasNext() { return i < items.size(); }
        @Override public int len() { return items.size(); }
        @Override public String next() { return items.get(i++); }
    }

    private final Context ctx;
    private final VpnService vpn;
    /** 0 every app, 1 every app except these, 2 only these. Empty means every app. */
    private final int routingMode;
    private final java.util.List<String> routingPackages = new ArrayList<>();
    public volatile ParcelFileDescriptor tun;
    /** The core's listener, kept so the interface can be reported again after the tunnel
     *  comes up: the default network becomes the tunnel itself at that moment, the
     *  callbacks stop mentioning the network underneath, and the core is left with no
     *  interface to dial on. */
    private static volatile InterfaceUpdateListener listenerRef;
    private static volatile Platform instance;

    public Platform(Context ctx, VpnService vpn) {
        this(ctx, vpn, 0, "");
    }

    public Platform(Context ctx, VpnService vpn, int mode, String packages) {
        this.ctx = ctx;
        this.vpn = vpn;
        this.routingMode = (mode == 1 || mode == 2) ? mode : 0;
        if (packages != null) {
            for (String name : packages.split("\n")) {
                String trimmed = name.trim();
                if (!trimmed.isEmpty()) routingPackages.add(trimmed);
            }
        }
        instance = this;
    }

    /**
     * Reports the network the tunnel actually rides on, once more. Called when the tunnel
     * is established, because that is the moment the system's default network becomes the
     * tunnel and the core would otherwise be told nothing about what is underneath it.
     */
    public static void reportUnderlying() {
        final Platform platform = instance;
        final InterfaceUpdateListener listener = listenerRef;
        if (platform == null || listener == null) return;
        // Never on the caller's thread: openTun is called by the core from inside its own
        // start, and calling back into the core from there is what a deadlock looks like.
        Thread worker = new Thread(() -> platform.reportUnderlyingNow(listener), "v2rust-interface");
        worker.setDaemon(true);
        worker.start();
    }

    private void reportUnderlyingNow(InterfaceUpdateListener listener) {
        ConnectivityManager cm =
            (ConnectivityManager) ctx.getSystemService(Context.CONNECTIVITY_SERVICE);
        if (cm == null) return;
        Network best = null;
        NetworkCapabilities bestCaps = null;
        for (Network network : cm.getAllNetworks()) {
            if (!carriesTraffic(cm, network)) continue;
            NetworkCapabilities caps = cm.getNetworkCapabilities(network);
            if (caps == null) continue;
            // Wifi first: on a phone it is the network the user chose, and on the emulator
            // it is the one with a route. Everything else is a fallback.
            if (best == null
                || (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                    && !bestCaps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI))) {
                best = network;
                bestCaps = caps;
            }
        }
        if (best == null) return;
        reportInterface(cm, best, listener, true);
    }

    @Override public boolean usePlatformAutoDetectInterfaceControl() { return true; }

    @Override public void autoDetectInterfaceControl(int fd) {
        // The core hands every socket it wants to keep out of the tunnel through here. If
        // the outbound never arrives, its traffic goes into the tunnel it is carrying and
        // the core reports that it has no interface to dial on, so each fd is recorded.
        boolean protectedOk = false;
        if (vpn != null) protectedOk = vpn.protect(fd);
        android.util.Log.i("v2rust-phase4", "protect fd " + fd + " ok=" + protectedOk);
    }

    @Override public int openTun(TunOptions options) throws Exception {
        if (vpn == null) throw new Exception("no vpn service");
        VpnService.Builder b = vpn.new Builder();
        b.setSession("v2rust");
        b.setMtu(Config.MTU);
        b.addAddress("172.19.0.1", 30);
        b.addAddress("fdfe:dcba:9876::1", 126);
        b.addDnsServer("1.1.1.1");
        b.addRoute("0.0.0.0", 0);
        b.addRoute("::", 0);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) b.setMetered(false);
        applyPerApp(b);
        ParcelFileDescriptor p = b.establish();
        if (p == null) throw new Exception("the system refused to create the tunnel");
        // The tunnel test asserts this line: establish() returned a real fd, not just a
        // service that claims to be running.
        android.util.Log.i("v2rust-phase4", "mobile UI tun fd " + p.getFd());
        tun = p;
        // From this moment the system's default network is the tunnel, and the core hears
        // nothing about the network underneath unless it is told: it then reports that it
        // has no interface to dial on and carries no traffic.
        reportUnderlying();
        return p.getFd();
    }

    /**
     * Which apps the tunnel carries, decided before establish() because that is the only
     * moment the system takes the list. The app's own package is never left outside its own
     * tunnel: it is the one carrying the subscription fetch and the update check, and a build
     * that filtered them out would look broken in a way nobody would connect to this setting.
     *
     * <p>"Only the chosen apps" with nothing chosen allows the app itself and nothing else.
     * The empty list used to fall through to the branch that routes everything, so the one
     * state the screen describes in those words was the one state that did the opposite; the
     * screen says what the tunnel does, so the tunnel has to do what the screen says.
     */
    private void applyPerApp(VpnService.Builder b) {
        String self = ctx.getPackageName();
        int applied = 0;
        if (routingMode == 2) {
            for (String name : routingPackages) {
                try { b.addAllowedApplication(name); applied++; } catch (RuntimeException | android.content.pm.PackageManager.NameNotFoundException ignored) { }
            }
            try { b.addAllowedApplication(self); applied++; } catch (RuntimeException | android.content.pm.PackageManager.NameNotFoundException ignored) { }
            android.util.Log.i("v2rust-phase4", "per-app only: " + applied + " package(s), the app included");
        } else if (routingMode == 1) {
            for (String name : routingPackages) {
                if (name.equals(self)) continue;
                try { b.addDisallowedApplication(name); applied++; } catch (RuntimeException | android.content.pm.PackageManager.NameNotFoundException ignored) { }
            }
            android.util.Log.i("v2rust-phase4", "per-app exclude: " + applied + " package(s)");
        } else {
            android.util.Log.i("v2rust-phase4", "per-app all: every app through the tunnel");
        }
    }

    /** The default network callback, so the core learns about a change of network. */
    private volatile ConnectivityManager.NetworkCallback monitor;
    /** The interface the core was last told about, so the same one is not repeated. */
    private static volatile String lastReported = "";

    /**
     * The core starts with the interface list it is given here, so the first report has
     * to arrive off the caller's thread: the core is still inside its own start when it
     * asks, and calling back into it from there is what a deadlock looks like.
     */
    @Override public void startDefaultInterfaceMonitor(final InterfaceUpdateListener listener) {
        final ConnectivityManager cm = (ConnectivityManager) ctx.getSystemService(Context.CONNECTIVITY_SERVICE);
        if (cm == null) return;
        closeDefaultInterfaceMonitor(listener);
        ConnectivityManager.NetworkCallback callback = new ConnectivityManager.NetworkCallback() {
            @Override public void onAvailable(Network network) {
                if (!carriesTraffic(cm, network)) return;
                // Tell the system which network the tunnel actually sits on. Every client
                // in the survey does this on a network change, and without it the tunnel
                // keeps pointing at whatever it was established over.
                if (vpn != null) vpn.setUnderlyingNetworks(new Network[] { network });
                reportInterface(cm, network, listener, false);
            }
            @Override public void onLinkPropertiesChanged(Network network, LinkProperties properties) {
                if (carriesTraffic(cm, network)) reportInterface(cm, network, listener, false);
            }
        };
        monitor = callback;
        listenerRef = listener;
        try {
            cm.registerDefaultNetworkCallback(callback);
        } catch (RuntimeException ignored) {
        }
        reportUnderlying();
        // The first report used to be guessed from getAllNetworks(), which on the emulator
        // returns two interfaces and the guess picked the one the core then could not dial
        // on: it logged "no available network interface" and carried nothing. The default
        // network callback is the system's own answer to which network is in use, and it
        // fires on registration, so nothing is guessed here any more.
    }

    /** True for a real network, never for this app's own tunnel. */
    private static boolean carriesTraffic(ConnectivityManager cm, Network network) {
        NetworkCapabilities caps = cm.getNetworkCapabilities(network);
        if (caps == null || caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return false;
        // Only a network the system has validated actually reaches the internet. The
        // emulator keeps a second interface that is up but not validated, and telling the
        // core to dial on that one leaves traffic going out and nothing coming back.
        if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) return false;
        return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
            || caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
            || caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
            || caps.hasTransport(NetworkCapabilities.TRANSPORT_BLUETOOTH);
    }

    private static void reportInterface(
        ConnectivityManager cm, Network network, InterfaceUpdateListener listener, boolean force) {
        try {
            LinkProperties lp = cm.getLinkProperties(network);
            if (lp == null || lp.getInterfaceName() == null) return;
            String name = lp.getInterfaceName();
            // A link-property change on the same interface is noise: the core already
            // knows where to dial, and telling it again mid-tunnel is what broke the
            // return path once traffic was already flowing.
            if (!force && name.equals(lastReported)) return;
            lastReported = name;
            int index = 0;
            try {
                NetworkInterface ni = NetworkInterface.getByName(name);
                if (ni != null) index = ni.getIndex();
            } catch (Exception ignored) {
            }
            listener.updateDefaultInterface(name, index, false, false);
            android.util.Log.i("v2rust-phase4", "default interface " + name + " index " + index);
        } catch (Exception ex) {
            android.util.Log.w("v2rust-phase4", "no default interface: " + ex.getClass().getSimpleName());
        }
    }

    @Override public void closeDefaultInterfaceMonitor(InterfaceUpdateListener listener) {
        ConnectivityManager.NetworkCallback callback = monitor;
        monitor = null;
        if (callback == null) return;
        try {
            ConnectivityManager cm = (ConnectivityManager) ctx.getSystemService(Context.CONNECTIVITY_SERVICE);
            if (cm != null) cm.unregisterNetworkCallback(callback);
        } catch (RuntimeException ignored) {
        }
    }

    @Override public io.nekohasekai.libbox.NetworkInterfaceIterator getInterfaces() {
        final List<io.nekohasekai.libbox.NetworkInterface> list = new ArrayList<>();
        try {
            for (NetworkInterface ni : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                if (!ni.isUp()) continue;
                io.nekohasekai.libbox.NetworkInterface n = new io.nekohasekai.libbox.NetworkInterface();
                n.setName(ni.getName());
                n.setIndex(ni.getIndex());
                try { n.setMTU(ni.getMTU()); } catch (Exception e) { n.setMTU(1500); }
                List<String> addrs = new ArrayList<>();
                for (java.net.InterfaceAddress ia : ni.getInterfaceAddresses()) {
                    if (ia.getAddress() == null) continue;
                    String text = ia.getAddress().getHostAddress();
                    // A link-local address carries its scope id, as in fe80::1%dummy0, and
                    // a scope id inside a prefix is not a prefix: the core refuses to parse
                    // one, and a panic in the core takes the whole app down with it.
                    int percent = text.indexOf('%');
                    if (percent >= 0) text = text.substring(0, percent);
                    addrs.add(text + "/" + ia.getNetworkPrefixLength());
                }
                n.setAddresses(new Strings(addrs));
                int flags = 1; // up
                if (ni.isLoopback()) flags |= 4;
                if (ni.isPointToPoint()) flags |= 8;
                n.setFlags(flags);
                n.setType(Libbox.InterfaceTypeOther);
                n.setDNSServer(new Strings(new ArrayList<String>()));
                n.setGateway(new Strings(new ArrayList<String>()));
                list.add(n);
            }
        } catch (Exception ignored) {
        }
        return new io.nekohasekai.libbox.NetworkInterfaceIterator() {
            private int i;
            @Override public boolean hasNext() { return i < list.size(); }
            @Override public io.nekohasekai.libbox.NetworkInterface next() { return list.get(i++); }
        };
    }

    /**
     * Which app owns a connection. The core dereferences what it gets back without
     * checking, so this must never return null: an unknown owner is a -1 user id, not
     * a null, or the core takes the whole process down with a segfault.
     */
    @Override public ConnectionOwner findConnectionOwner(int ipProtocol, String sourceAddress, int sourcePort, String destinationAddress, int destinationPort) {
        ConnectionOwner owner = new ConnectionOwner();
        int uid = -1;
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                ConnectivityManager cm = (ConnectivityManager) ctx.getSystemService(Context.CONNECTIVITY_SERVICE);
                if (cm != null) {
                    uid = cm.getConnectionOwnerUid(ipProtocol,
                        new InetSocketAddress(InetAddress.getByName(sourceAddress), sourcePort),
                        new InetSocketAddress(InetAddress.getByName(destinationAddress), destinationPort));
                }
            }
        } catch (Exception ignored) {
        }
        owner.setUserId(uid);
        return owner;
    }
    @Override public boolean underNetworkExtension() { return false; }
    /** 1.14.9 asks this before it uses anything an app store forbids. Nothing here is
     *  distributed through one, and there is no Android equivalent to answer, so it is
     *  false: the same answer iOS gives outside the App Store. */
    @Override public boolean underAppStore() { return false; }
    @Override public boolean includeAllNetworks() { return false; }
    @Override public void clearDNSCache() { }
    @Override public WIFIState readWIFIState() { return null; }
    @Override public LocalDNSTransport localDNSTransport() { return null; }
    @Override public void startNeighborMonitor(NeighborUpdateListener listener) { }
    @Override public void closeNeighborMonitor(NeighborUpdateListener listener) { }
    @Override public boolean usePlatformShell() { return false; }
    @Override public void checkPlatformShell() throws Exception { throw new Exception("not supported"); }
    @Override public ShellSession openShellSession(PlatformUser u, String c, StringIterator e, String t, int r, int co) throws Exception {
        throw new Exception("not supported");
    }
    @Override public String readSystemSSHHostKey() throws Exception { throw new Exception("not supported"); }
    @Override public String lookupSFTPServer() throws Exception { throw new Exception("not supported"); }
    @Override public String tailscaleHostname() { return "v2rust"; }
    @Override public boolean usePlatformBridge() { return false; }
    @Override public BridgeSession createBridge(BridgeOptions options) throws Exception { throw new Exception("not supported"); }
    @Override public PlatformUser lookupUser(String username) throws Exception { throw new Exception("not supported"); }
    @Override public void registerMyInterface(String name) { }
    @Override public void sendNotification(Notification notification) { }
    @Override public void cancelNotification(String identifier, int typeID) { }
}
