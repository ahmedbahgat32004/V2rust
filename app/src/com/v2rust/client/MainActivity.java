package com.v2rust.client;

import android.app.Activity;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.VpnService;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.util.List;

public class MainActivity extends Activity {

    private static final int REQ_VPN = 1001;

    private Store store;
    private LinearLayout listBox;
    private TextView statusView;
    private TextView trafficView;
    private Button connectButton;
    private EditText input;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private Config.Server selected;
    private String pendingConfig;
    private String pendingName;
    private String lastState = "";

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Crash.install(this);
        store = new Store(this);
        setContentView(buildUi());
        refreshList();
        ui.post(tick);
    }

    @Override protected void onDestroy() {
        ui.removeCallbacks(tick);
        super.onDestroy();
    }

    private View buildUi() {
        int pad = dp(16);
        ScrollView scroll = new ScrollView(this);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(pad, pad, pad, pad);
        scroll.addView(root);

        TextView title = new TextView(this);
        title.setText("v2rust");
        title.setTextSize(22);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);

        statusView = new TextView(this);
        statusView.setTextSize(15);
        statusView.setPadding(0, dp(8), 0, 0);
        root.addView(statusView);

        trafficView = new TextView(this);
        trafficView.setTextSize(13);
        trafficView.setPadding(0, dp(2), 0, dp(10));
        root.addView(trafficView);

        connectButton = new Button(this);
        connectButton.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) { toggle(); }
        });
        root.addView(connectButton);

        root.addView(section("Servers"));
        listBox = new LinearLayout(this);
        listBox.setOrientation(LinearLayout.VERTICAL);
        root.addView(listBox);

        input = new EditText(this);
        input.setHint("vless:// or vmess:// link");
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        input.setTextSize(12);
        root.addView(input);

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        Button add = new Button(this);
        add.setText("Add");
        add.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) { addLink(input.getText().toString()); }
        });
        Button paste = new Button(this);
        paste.setText("Paste");
        paste.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) { pasteLink(); }
        });
        row.addView(add);
        row.addView(paste);
        root.addView(row);

        root.addView(section("Settings"));
        CheckBox ipv6 = new CheckBox(this);
        ipv6.setText("IPv6 through the tunnel");
        ipv6.setChecked(store.ipv6());
        ipv6.setOnCheckedChangeListener(new android.widget.CompoundButton.OnCheckedChangeListener() {
            @Override public void onCheckedChanged(android.widget.CompoundButton b, boolean checked) {
                store.setIpv6(checked);
                toast(checked ? "IPv6 will be carried through the server on the next connection"
                        : "IPv6 will be blocked on the next connection");
            }
        });
        root.addView(ipv6);

        TextView note = new TextView(this);
        note.setTextSize(11);
        note.setText("Off is the safe setting: no IPv6 traffic leaves the phone on a path the server does not carry. "
                + "On means IPv6 addresses travel inside the connection to the server. Takes effect on the next connection.");
        root.addView(note);

        final String crash = Crash.last(this);
        if (crash != null) {
            TextView box = new TextView(this);
            box.setTextSize(11);
            box.setTextColor(Color.parseColor("#B3261E"));
            box.setPadding(0, dp(12), 0, 0);
            box.setText("Last crash:\n" + crash);
            box.setOnClickListener(new View.OnClickListener() {
                @Override public void onClick(View v) {
                    Crash.clear(MainActivity.this);
                    toast("cleared");
                }
            });
            root.addView(box);
        }

        TextView about = new TextView(this);
        about.setTextSize(11);
        about.setPadding(0, dp(18), 0, 0);
        about.setText("Core: sing-box " + safeVersion() + ", GPLv3. v2rust 1.0.");
        root.addView(about);
        return scroll;
    }

    private String safeVersion() {
        try {
            String version = io.nekohasekai.libbox.Libbox.goVersion();
            android.util.Log.i("v2rust-smoke", "libbox JNI ready");
            return version;
        } catch (Throwable t) {
            android.util.Log.e("v2rust-smoke", "libbox JNI initialization failed", t);
            return "1.14.8";
        }
    }

    private TextView section(String text) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextSize(13);
        t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setPadding(0, dp(18), 0, dp(4));
        return t;
    }

    private int dp(int v) {
        return Math.round(getResources().getDisplayMetrics().density * v);
    }

    private void toast(String s) {
        Toast.makeText(this, s, Toast.LENGTH_SHORT).show();
    }

    private void pasteLink() {
        try {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            CharSequence t = cm.getPrimaryClip() == null || cm.getPrimaryClip().getItemCount() == 0
                    ? null : cm.getPrimaryClip().getItemAt(0).coerceToText(this);
            if (t == null) {
                toast("the clipboard is empty");
                return;
            }
            input.setText(t.toString().trim());
            addLink(t.toString());
        } catch (Throwable e) {
            toast("could not read the clipboard");
        }
    }

    private void addLink(String text) {
        if (text == null || text.trim().isEmpty()) {
            toast("paste a link first");
            return;
        }
        try {
            Config.Server s = Config.parse(text.trim());
            store.add(s);
            input.setText("");
            refreshList();
            toast("added " + s.title());
        } catch (Throwable e) {
            toast(CoreService.describe(e));
        }
    }

    private void refreshList() {
        listBox.removeAllViews();
        List<Config.Server> servers = store.servers();
        String active = store.activeRaw();
        if (servers.isEmpty()) {
            TextView empty = new TextView(this);
            empty.setText("No servers yet. Paste a link below.");
            empty.setTextSize(12);
            listBox.addView(empty);
            return;
        }
        for (final Config.Server s : servers) {
            LinearLayout card = new LinearLayout(this);
            card.setOrientation(LinearLayout.VERTICAL);
            card.setPadding(dp(10), dp(8), dp(10), dp(8));

            LinearLayout head = new LinearLayout(this);
            head.setOrientation(LinearLayout.HORIZONTAL);
            head.setGravity(Gravity.CENTER_VERTICAL);

            LinearLayout text = new LinearLayout(this);
            text.setOrientation(LinearLayout.VERTICAL);
            TextView name = new TextView(this);
            name.setText(s.title());
            name.setTextSize(15);
            if (s.raw.equals(active)) {
                name.setTypeface(Typeface.DEFAULT_BOLD);
                name.setTextColor(Color.parseColor("#1B7F5A"));
            }
            TextView sub = new TextView(this);
            sub.setText(s.subtitle());
            sub.setTextSize(11);
            text.addView(name);
            text.addView(sub);
            head.addView(text, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

            final TextView pingView = new TextView(this);
            pingView.setTextSize(12);
            pingView.setPadding(dp(6), 0, dp(6), 0);
            pingView.setText("--");
            head.addView(pingView);

            Button ping = new Button(this);
            ping.setText("Ping");
            ping.setOnClickListener(new View.OnClickListener() {
                @Override public void onClick(View v) {
                    pingView.setText("...");
                    boolean through = "connected".equals(CoreService.phase) && s.raw.equals(store.activeRaw());
                    Ping.run(MainActivity.this, s, through, new Ping.Done() {
                        @Override public void onResult(final String text, final boolean ok) {
                            ui.post(new Runnable() {
                                @Override public void run() {
                                    pingView.setText(text);
                                    pingView.setTextColor(ok ? Color.parseColor("#1B7F5A") : Color.parseColor("#B3261E"));
                                }
                            });
                        }
                    });
                }
            });
            head.addView(ping);
            card.addView(head);

            LinearLayout actions = new LinearLayout(this);
            actions.setOrientation(LinearLayout.HORIZONTAL);
            Button use = new Button(this);
            use.setText(s.raw.equals(active) ? "Selected" : "Select");
            use.setOnClickListener(new View.OnClickListener() {
                @Override public void onClick(View v) {
                    store.setActiveRaw(s.raw);
                    selected = s;
                    refreshList();
                }
            });
            Button remove = new Button(this);
            remove.setText("Remove");
            remove.setOnClickListener(new View.OnClickListener() {
                @Override public void onClick(View v) {
                    store.remove(s);
                    if (s.raw.equals(store.activeRaw())) store.setActiveRaw("");
                    refreshList();
                }
            });
            actions.addView(use);
            actions.addView(remove);
            card.addView(actions);

            View divider = new View(this);
            divider.setLayoutParams(new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)));
            divider.setBackgroundColor(Color.parseColor("#22000000"));

            listBox.addView(card);
            listBox.addView(divider);
        }
    }

    private Config.Server activeServer() {
        String raw = store.activeRaw();
        if (raw.isEmpty()) {
            List<Config.Server> all = store.servers();
            return all.isEmpty() ? null : all.get(0);
        }
        for (Config.Server s : store.servers()) if (s.raw.equals(raw)) return s;
        return null;
    }

    private void toggle() {
        String phase = CoreService.phase;
        if ("connected".equals(phase) || "connecting".equals(phase)) {
            startService(new Intent(this, CoreService.class).setAction(CoreService.ACTION_STOP));
            return;
        }
        Config.Server s = activeServer();
        if (s == null) {
            toast("add a server first");
            return;
        }
        String cfg;
        try {
            cfg = Builder.build(s, store.ipv6());
            io.nekohasekai.libbox.Libbox.checkConfig(cfg);
        } catch (Throwable t) {
            toast("config refused: " + CoreService.describe(t));
            return;
        }
        Intent consent = VpnService.prepare(this);
        if (consent != null) {
            pendingConfig = cfg;
            pendingName = s.title();
            startActivityForResult(consent, REQ_VPN);
            return;
        }
        startCore(cfg, s.title());
    }

    private void startCore(String cfg, String name) {
        Intent i = new Intent(this, CoreService.class)
                .setAction(CoreService.ACTION_START)
                .putExtra(CoreService.EXTRA_CONFIG, cfg)
                .putExtra(CoreService.EXTRA_NAME, name);
        startService(i);
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == REQ_VPN) {
            if (result == RESULT_OK && pendingConfig != null) {
                startCore(pendingConfig, pendingName);
            } else {
                toast("the system did not allow the vpn");
            }
            pendingConfig = null;
            pendingName = null;
        }
    }

    private final Runnable tick = new Runnable() {
        @Override public void run() {
            try {
                paint();
            } catch (Throwable ignored) {
            }
            ui.postDelayed(this, 1000);
        }

        private void paint() {
            String state = CoreService.state();
            statusView.setText(state);
            statusView.setTextColor(state.startsWith("error") ? Color.parseColor("#B3261E")
                    : state.equals("connected") ? Color.parseColor("#1B7F5A") : Color.parseColor("#444444"));
            if (CoreService.traffic) {
                trafficView.setText("up " + fmt(CoreService.up) + "    down " + fmt(CoreService.down));
            } else if (state.equals("connected")) {
                trafficView.setText("traffic counters not available yet");
            } else {
                trafficView.setText("");
            }
            boolean up = state.equals("connected") || state.equals("connecting");
            connectButton.setText(up ? "Disconnect" : "Connect");
            if (!state.equals(lastState)) {
                lastState = state;
                refreshList();
            }
        }
    };

    private static String fmt(long bytes) {
        if (bytes < 1024) return bytes + " B";
        double k = bytes / 1024.0;
        if (k < 1024) return String.format("%.1f KB", k);
        double m = k / 1024.0;
        if (m < 1024) return String.format("%.1f MB", m);
        return String.format("%.2f GB", m / 1024.0);
    }
}
