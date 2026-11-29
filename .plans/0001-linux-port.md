# cmux på Linux

Mål: cmux kører som daglig driver på denne maskine (Ubuntu 26.04, GNOME på Wayland, AMD GPU, x86_64) med samme funktioner som macOS-appen, og alt er bygget fra forken `Mosekjaer/cmux`. GUI'en er en ny GTK4-frontend, `cmux-gtk`, oven på den Rust-motor, der allerede ligger i repoet.

Færdig betyder: paritetsmatricen i `docs/linux/parity.md` har ingen røde rækker uden for non-goals, hver grøn række har en kommando eller et skærmbillede som bevis, og en ren `scripts/linux/bootstrap.sh && scripts/linux/install-user.sh` giver en cmux, der starter fra GNOME's app-oversigt efter genstart.

## Skærme

```wireframe desktop: cmux — flowdule-api
<div class="wf-topbar">
  <div class="wf-row"><button>Sidebar</button><strong>flowdule-api</strong><span class="wf-muted">~/Documents/dev/flowdule/api · main</span></div>
  <div class="wf-row"><span class="wf-badge is-warn">2 ulæste</span><button>Notifikationer</button><button class="primary">Nyt workspace</button></div>
</div>
<div class="wf-split">
  <div class="wf-sidebar">
    <div class="wf-nav-item is-active">flowdule-api<br><span class="wf-muted">main · Claude venter på svar</span></div>
    <div class="wf-nav-item">knotdock-web<br><span class="wf-muted">feat/board · :5173</span></div>
    <div class="wf-nav-item">kit<br><span class="wf-muted">main · cargo test kører</span></div>
    <div class="wf-nav-item">cmux<br><span class="wf-muted">linux-port</span></div>
  </div>
  <div class="wf-col">
    <div class="wf-grid cols-2">
      <div class="wf-col">
        <div class="wf-tabs"><div class="wf-tab is-active">claude</div><div class="wf-tab">zsh</div><div class="wf-tab">+</div></div>
        <div class="wf-card is-selected">
          <p><strong>● Claude Code</strong></p>
          <p>Skal jeg køre migrationen pos_sales_up.sql mod den lokale database?</p>
          <p class="wf-muted">1. Ja &nbsp; 2. Nej, vis SQL først</p>
          <span class="wf-badge is-warn">Venter på svar</span>
        </div>
      </div>
      <div class="wf-col">
        <div class="wf-tabs"><div class="wf-tab is-active">localhost:5080/swagger</div><div class="wf-tab">+</div></div>
        <div class="wf-toolbar"><button>←</button><button>→</button><button>↻</button><input value="http://localhost:5080/swagger"></div>
        <div class="wf-card">
          <p><strong>FlowDule API v1</strong></p>
          <p class="wf-muted">POST /pos/sales · GET /booking/slots · GET /customers</p>
        </div>
      </div>
    </div>
    <div class="wf-tabs"><div class="wf-tab is-active">dotnet watch</div><div class="wf-tab">+</div></div>
    <div class="wf-card">
      <p>info: Microsoft.Hosting.Lifetime[14] Now listening on: http://localhost:5080</p>
      <p class="wf-muted">dotnet watch ⌚ Waiting for a file to change before restarting</p>
    </div>
  </div>
</div>
```

```wireframe desktop: cmux — første start
<div class="wf-topbar">
  <div class="wf-row"><button>Sidebar</button><strong>cmux</strong></div>
  <div class="wf-row"><button>Notifikationer</button></div>
</div>
<div class="wf-split">
  <div class="wf-sidebar">
    <div class="wf-nav-item is-disabled">Ingen workspaces</div>
  </div>
  <div class="wf-empty">
    <strong>Ingen workspaces endnu</strong>
    <p class="wf-muted">Et workspace er en mappe med sine terminaler, browser-faner og agenter. Sessionen gemmes og kommer tilbage efter genstart.</p>
    <div class="wf-row"><button class="primary">Åbn mappe som workspace</button><button>Tomt workspace i ~</button></div>
    <p class="wf-muted"><span class="wf-kbd">Ctrl</span> <span class="wf-kbd">Shift</span> <span class="wf-kbd">N</span> nyt workspace · <span class="wf-kbd">Ctrl</span> <span class="wf-kbd">Shift</span> <span class="wf-kbd">P</span> kommandopalet</p>
  </div>
</div>
```

```wireframe desktop: cmux — motoren svarer ikke
<div class="wf-topbar">
  <div class="wf-row"><button>Sidebar</button><strong>cmux</strong></div>
  <span class="wf-badge is-error">Ingen forbindelse</span>
</div>
<div class="wf-col">
  <div class="wf-note is-error">Kan ikke nå cmux-tui på /run/user/1000/cmux/main.sock. Dine terminaler kører videre i motoren, hvis den stadig er i live.</div>
  <div class="wf-card">
    <p><strong>systemctl --user status cmux-tui</strong></p>
    <p class="wf-muted">Active: failed (Result: exit-code) siden 14:02:11 · 3 genstarter</p>
  </div>
  <div class="wf-row"><button class="primary">Genstart motoren</button><button>Vis log</button><button>Prøv igen</button></div>
  <p class="wf-muted">Forsøger automatisk igen om 4 s.</p>
</div>
```

```wireframe panel: Notifikationer
<div class="wf-spread"><h2>Notifikationer</h2><button>Markér alle læst</button></div>
<div class="wf-list">
  <div class="wf-list-item wf-spread">
    <div class="wf-col"><strong>Claude venter på svar</strong><span class="wf-muted">flowdule-api · claude · 14:07</span></div>
    <span class="wf-badge is-warn">Ulæst</span>
  </div>
  <div class="wf-list-item wf-spread">
    <div class="wf-col"><strong>cargo test færdig: 212 bestået</strong><span class="wf-muted">kit · zsh · 14:03</span></div>
    <span class="wf-badge is-warn">Ulæst</span>
  </div>
  <div class="wf-list-item wf-spread">
    <div class="wf-col"><strong>Codex er færdig</strong><span class="wf-muted">knotdock-web · codex · 13:41</span></div>
    <span class="wf-badge">Læst</span>
  </div>
</div>
<button class="primary">Gå til nyeste ulæste</button>
```

```wireframe panel: Kommandopalet
<input value="split">
<div class="wf-list">
  <div class="wf-list-item wf-spread is-selected"><span>Split højre</span><span><span class="wf-kbd">Ctrl</span> <span class="wf-kbd">Shift</span> <span class="wf-kbd">D</span></span></div>
  <div class="wf-list-item wf-spread"><span>Split ned</span><span><span class="wf-kbd">Ctrl</span> <span class="wf-kbd">Shift</span> <span class="wf-kbd">E</span></span></div>
  <div class="wf-list-item wf-spread"><span>Åbn browser i split</span><span><span class="wf-kbd">Ctrl</span> <span class="wf-kbd">Shift</span> <span class="wf-kbd">L</span></span></div>
  <div class="wf-list-item"><span class="wf-muted">Gå til workspace: knotdock-web</span></div>
</div>
```

macOS-appen bruger Cmd; på GNOME er Super optaget af skallen, så standardgenvejene er Ctrl+Shift som vist, og alle genveje kan ændres i indstillinger.

## Kontekst og scope

Forken ligger i `~/Documents/dev/cmux` med `origin = Mosekjaer/cmux` og `upstream = manaflow-ai/cmux`. Submodulerne er ikke hentet endnu. Alt arbejde bliver i forken; der sendes ingen PR'er upstream.

**macOS-appen kan ikke portes.** `Sources/` har 2778 Swift-filer; 846 importerer AppKit, 396 SwiftUI, 102 WebKit. Splits og faner kommer fra Bonsplit, et AppKit-bibliotek, og terminalen er GhosttyKit som `.xcframework`. Kun 63 af 260 Swift-targets bygger på Linux (`scripts/ci/linux_swift_targets.json`), og det er kernelogik uden UI. Swift-koden bruges som facit for adfærd, ikke som kode.

**Motoren kører allerede på Linux.** `cmux-tui/` er et Rust-workspace med workspaces, splits, faner, browser-ruder via CDP, agent-hooks, sessionsjournal, plugins, remote og et kontrol-socket. Terminaltilstanden kommer fra libghostty-vt, bygget fra `ghostty`-submodulet med Zig 0.16.0. Upstream bygger den til `x86_64-unknown-linux-musl` i CI.

**Motoren er lavet til flere frontends.** `cmux-tui/spec/frontends.md` beskriver kontrakten: frontend'en forbinder til Unix-socket'et, abonnerer på træet af workspaces, og tilslutter hver terminal i render-tilstand. Serveren sender færdige, stylede tekstrækker (`render-state`, `render-delta`); frontend'en tegner dem og sender taster tilbage. Der skal ikke køre en terminalemulator i GUI'en. `cmux-tui/frontends/web` er en fungerende referenceklient i React på ca. 100 filer, og `cmux-tui/bindings/rust` er et typet Rust-SDK til protokollen.

Upstream udgiver også en Chromium-baseret Linux-GUI ("cmux Browser"), men den udvikles i et privat repo og er derfor ikke en del af denne plan.

```mermaid
flowchart TB
  subgraph gui["cmux-gtk — ny crate"]
    win["Vindue, sidebar, splits, faner<br/>GTK4 + libadwaita"]
    term["TerminalView<br/>tegner render-rækker med Pango"]
    bview["BrowserView<br/>viser frames, sender mus og taster"]
    prov["Browser-provider<br/>starter Chrome, registrerer CDP"]
    notif["GNotification, kommandopalet, indstillinger"]
  end
  subgraph motor["Motor — findes i forken"]
    sdk["cmux-sdk — bindings/rust"]
    core["cmux-tui-core — mux, PTY, journal"]
    vt["libghostty-vt"]
    cdp["cmux-tui-cdp"]
    hook["cmux-tui-hook — agent-hooks"]
  end
  chromium["Google Chrome — egen profil"]
  agents["Claude Code, Codex m.fl."]
  win --> sdk
  term --> sdk
  bview --> sdk
  notif --> sdk
  sdk -- "Unix-socket, JSON-linjer" --> core
  core --> vt
  core --> cdp
  prov -- "register-browser-provider" --> core
  prov --> chromium
  cdp -- "CDP screencast" --> chromium
  agents --> hook
  hook --> core
```
*Lagdeling af Linux-udgaven som blokdiagram (pile = "kalder"). Bemærk at `cmux-gtk` kun taler med motoren gennem SDK'et: terminaltilstand, browser-frames og notifikationer ejes af `cmux-tui-core`, så GUI'en kan lukkes og åbnes igen uden at terminalerne dør.*

### Non-goals

| macOS-funktion | På Linux |
|---|---|
| Sparkle-opdatering | `git pull` + genbyg |
| Menu bar extra, Dock-badge | Desktop-notifikationer og ulæst-tæller i vinduet |
| Finder Services "New Workspace Here" | `.desktop`-handling og Nautilus-script |
| iOS-companion-parring (`mobile.*`) | Udelades |
| iOS-simulator-streaming | Udelades |
| `TunnelExtension` (NetworkExtension) | Udelades |
| Computer use | Udelades |

COSMIC og andre compositors end GNOME/Mutter, Windows, aarch64 og pakning til andre maskiner er uden for scope. En ren TUI er ikke et acceptabelt slutresultat; GUI er et krav.

## Løsning

```callout decision GTK4 + libadwaita i Rust, som crate i cmux-tui-workspacet
`cmux-tui/crates/cmux-gtk` skrives med `gtk4-rs` og `libadwaita`. Den ligger i samme Cargo-workspace som motoren, så den kan bruge `cmux-sdk` direkte og bygges med samme toolchain. libadwaita giver GNOME-korrekt headerbar, sidebar (`AdwNavigationSplitView`), faner (`AdwTabView`) og dialoger uden egen styling.
```

````columns Terminal: render-rækker | Terminal: VTE-widget | Terminal: libghostty-overflade
Serveren sender stylede tekstrækker; en egen `gtk::Widget` tegner dem med Pango og cacher ét layout pr. række.

Samme tilstand som motoren, ingen parser-afdrift. Det er den vej, spec'en anbefaler, og `frontends/web/src/lib/renderModel.ts` er forlæg.

Mus i terminalprogrammer mangler i render-tilstand og skal tilføjes i motoren.
---
VTE fodres med rå bytes i byte-tilstand. Hurtigst at få op.

To terminalemulatorer med hver sin fortolkning; Ghostty-specifikke ting som Kitty-grafik går tabt. Giver et andet udseende end macOS-appen.
---
Fuld Ghostty-rendering med GPU, som på macOS.

Ghosttys indlejringsflade findes til Metal; Linux-appen er Ghosttys egen GTK-app og kan ikke indlejres. Kræver arbejde i Ghostty-forken i Zig.
````

```callout decision Terminaler tegnes fra serverens render-rækker
Første version tegner med Pango. Bliver scroll-hastigheden for lav i store ruder, skiftes tegnelaget til et glyf-atlas i `GtkGLArea` uden at ændre protokolsiden. Musestøtte i terminalprogrammer (vim, htop) løses ved at tilføje en `send-mouse`-kommando i `cmux-tui-core`; spec'en nævner den selv som manglende.
```

```callout decision Browser-ruder kører i Chromium via motoren, ikke i WebKitGTK
Motoren viser browser-ruder ved at streame frames fra en CDP-udbyder og tage mus og taster retur. `cmux-gtk` starter en Chromium med remote debugging og melder den til med `register-browser-provider`. Så ejer motoren browseren, og agenternes browser-automation virker på præcis de faner, man ser. En indlejret WebKitGTK-visning ville være usynlig for motoren og dermed for agenterne. WebKitGTK bruges kun til de lokale HTML-visninger (`webviews/` til diff, `agent-chat/`).
```

```callout decision Eget navn: Tallymux
Appen hedder "Tallymux" med app-id `com.mosekjaer.Tallymux`, så den ikke forveksles med upstreams cmux i app-oversigten, i notifikationer eller i fejlrapporter. Binæren hedder `tallymux`. Motoren og dens CLI beholder navnet `cmux-tui`, og crate-mappen hedder fortsat `cmux-gtk`, så merges fra upstream ikke rammer omdøbte stier. Navnet står ét sted (`APP_ID` og `APP_NAME` i `main.rs`) og `.desktop`-filen.
```

```callout decision Browser-ruder bruger den installerede Google Chrome
Udbyderen starter `/usr/bin/google-chrome` med egen profilmappe under `~/.local/share/tallymux/chrome-profile`, så den ikke deler cookies eller faner med den daglige browser. Der installeres ingen separat Chromium.
```

```callout decision cmux-tui er CLI'en; en shim dækker macOS-verberne
Swift-CLI'en taler macOS-appens socket og bygges ikke. `cmux-tui`-binæren er CLI på Linux (`cmux-tui/spec/cli.md`). Hvor skills og hooks kalder `cmux notify`, `cmux identify` og lignende, oversætter `scripts/linux/cmux` til de tilsvarende `cmux-tui`-kommandoer. Swift-toolchainen installeres ikke.
```

```callout decision Forken holdes flettebar med upstream
Linux-arbejdet ligger i nye stier (`cmux-tui/crates/cmux-gtk/`, `scripts/linux/`, `docs/linux/`). Ændringer i eksisterende crates holdes små og isolerede, så `git merge upstream/main` kan køres jævnligt og motoren følger med upstream.
```

### Paritet

Kolonnen "Arbejde" er vurderet ud fra kildekoden; intet er kørt endnu. Fase 0 erstatter den med målte resultater pr. action i `cmux-tui/spec/inventory.json` (58 TUI-actions, 54 menu-actions, 28 feature-familier).

| Funktion på macOS | Motor | Arbejde i cmux-gtk |
|---|---|---|
| Workspaces, lodrette faner, omdøbning, træk-og-slip | Findes | Sidebar |
| Splits og faner i ruder | Findes | Layout, delere, fanebjælke |
| Terminal | Findes | TerminalView, input, markering, udklipsholder, scrollback |
| Mus i terminalprogrammer | Mangler | `send-mouse` i motoren + videresendelse |
| Notifikationsringe og -panel | Findes | Ring på rude og sidebar, panel, `GNotification` |
| Indbygget browser | Findes, kræver udbyder | BrowserView, omnibar, Chromium-udbyder |
| Browser-automation for agenter | Findes | Ingen, følger med udbyderen |
| Socket-API og CLI | Findes | `cmux`-shim |
| Agent-hooks | Findes | Opsætningsdialog; Linux-wrapper til Claude Code |
| Sessionsgendannelse | Findes | Gem vinduets projektion med `put-frontend-projection` |
| Kommandopalet | Ingen | Palet med `nucleo`-crate, actions fra inventaret |
| Indstillinger og genveje | Konfigfil findes | Indstillingsvindue |
| SSH og remote | Findes | Dialog til tilslutning, status i sidebar |
| Diff-viser | `Native/DiffSidecar` | WebKitGTK-rude med `webviews/` |
| Agent-chat | `agent-chat/` (bun) | WebKitGTK-rude, start af sidecar |
| Cloud-VM'er | `cmux-cloud-cli` | Liste og tilslutning; kræver upstream-konto |
| Plugins og sidebar-plugins | Findes | Værtsflade i sidebar |
| Flere vinduer | Projektion pr. vindue | `AdwApplicationWindow` pr. projektion |

## Filer

```files
+ .plans/0001-linux-port.md                                   # denne plan
+ docs/linux/parity.md                                        # paritetsmatrix med bevis pr. række
+ scripts/linux/bootstrap.sh                                  # apt-pakker, Zig 0.16.0, submodul, build
+ scripts/linux/install-user.sh                               # binærer til ~/.local/bin, .desktop, ikon, systemd-unit
+ scripts/linux/cmux-tui.service                              # systemd --user, headless motor
+ scripts/linux/cmux                                          # shim: macOS-CLI-verber -> cmux-tui
+ scripts/linux/com.mosekjaer.Tallymux.desktop                # app-oversigt, "Åbn mappe i Tallymux"
+ cmux-tui/crates/cmux-gtk/Cargo.toml                         # gtk4, libadwaita, webkit6, cmux-sdk, nucleo
+ cmux-tui/crates/cmux-gtk/src/main.rs                        # AdwApplication, enkeltinstans, D-Bus-aktivering
+ cmux-tui/crates/cmux-gtk/src/client.rs                      # forbindelse, identify, subscribe, genforbindelse
+ cmux-tui/crates/cmux-gtk/src/tree.rs                        # workspace-træ: snapshot + deltaer
+ cmux-tui/crates/cmux-gtk/src/window.rs                      # headerbar, sidebar, indholdsområde
+ cmux-tui/crates/cmux-gtk/src/sidebar.rs                     # workspace-liste, ringe, træk-og-slip
+ cmux-tui/crates/cmux-gtk/src/layout.rs                      # split-træ -> GtkPaned, set-split-ratio
+ cmux-tui/crates/cmux-gtk/src/terminal_view.rs               # render-state/delta -> Pango, markør, markering
+ cmux-tui/crates/cmux-gtk/src/keys.rs                        # GDK-taster -> send-key / send
+ cmux-tui/crates/cmux-gtk/src/browser_view.rs                # frames, browser-mouse, browser-key, omnibar
+ cmux-tui/crates/cmux-gtk/src/browser_provider.rs            # start Chromium, register-browser-provider
+ cmux-tui/crates/cmux-gtk/src/notifications.rs               # notification-events -> ring, panel, GNotification
+ cmux-tui/crates/cmux-gtk/src/palette.rs                     # kommandopalet
+ cmux-tui/crates/cmux-gtk/src/settings.rs                    # indstillinger og genveje
+ cmux-tui/crates/cmux-gtk/src/web_pane.rs                    # WebKitGTK til diff og agent-chat
~ cmux-tui/Cargo.toml                                         # tilføj crates/cmux-gtk som member, ikke default-member
~ cmux-tui/crates/cmux-tui-core/src/server.rs                 # send-mouse, send-focus
~ cmux-tui/spec/commands.md                                   # dokumentér send-mouse, send-focus
~ cmux-tui/spec/inventory.json                                # CI kræver, at nye kommandoer er klassificeret
cmux-tui/spec/frontends.md                                    # frontend-kontrakten
cmux-tui/spec/render.md                                       # render-rækkernes format
cmux-tui/spec/events.md                                       # events og scoping
cmux-tui/spec/native-frontend.md                              # hvad frontend'en selv ejer
cmux-tui/bindings/rust/src/client.rs                          # SDK-klienten
cmux-tui/frontends/web/src/lib/renderModel.ts                 # forlæg: render-model
cmux-tui/frontends/web/src/lib/keyEncoding.ts                 # forlæg: tastekodning
cmux-tui/frontends/web/src/lib/tree.ts                        # forlæg: træ og deltaer
cmux-tui/frontends/web/src/lib/splitDrag.ts                   # forlæg: delere
cmux-tui/crates/ghostty-vt-sys/build.rs                       # kører zig build mod ../../../ghostty
cmux-tui/docs/agent-hooks.md                                  # hook-opsætning
cmux-tui/docs/browser-panes.md                                # browser-ruder og udbyder
Resources/bin/cmux-claude-wrapper                             # macOS-wrapper, forlæg for Linux
```

## Nøglekode

````tabs
=== bootstrap.sh
```bash
#!/usr/bin/env bash
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"

sudo apt-get install -y clang pkg-config libsqlite3-dev \
  libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev
# Browser-ruder bruger /usr/bin/google-chrome, som allerede er installeret.

# Zig 0.16.0 præcist; snap har kun 0.17.1, apt en anden version.
ZIG_DIR="$HOME/.local/zig-0.16.0"
if [ ! -x "$ZIG_DIR/zig" ]; then
  mkdir -p "$ZIG_DIR"
  curl -fsSL https://ziglang.org/download/0.16.0/zig-x86_64-linux-0.16.0.tar.xz \
    | tar -xJ -C "$ZIG_DIR" --strip-components=1
fi
export ZIG="$ZIG_DIR/zig"

git -C "$ROOT" submodule update --init --depth 1 ghostty
cargo build --release --manifest-path "$ROOT/cmux-tui/Cargo.toml" -p cmux-tui -p cmux-gtk
```
=== terminal_view.rs
```rust
/// Én tilsluttet terminal. Ejer lease og den seneste render-tilstand.
pub struct TerminalView {
    surface: SurfaceId,
    lease: ViewLease,          // fra attach-surface, mode "render"
    grid: GridSize,            // cols x rows, sat af render-state / full delta
    rows: Vec<RowCache>,       // ét pango::Layout pr. række, genopbygges kun for ændrede rækker
    cursor: Cursor,
    cell: CellMetrics,         // px pr. celle fra fontmetrik
}

impl TerminalView {
    fn apply(&mut self, ev: RenderEvent) {
        match ev {
            RenderEvent::State(s) => self.replace_all(s),
            RenderEvent::Delta(d) if d.full => self.replace_all(d.into()),
            RenderEvent::Delta(d) => { for r in d.rows { self.rows[r.row].set(r.runs); } self.cursor = d.cursor; }
            RenderEvent::ScrollChanged(p) => self.viewport = p,
            RenderEvent::Detached => self.detached = true,
        }
        self.queue_draw();
    }
    /// Størrelsesændring: px -> celler, meld viewet og tag geometrien.
    fn resized(&self, w: i32, h: i32) { /* resize-attached-view med lease */ }
}
```
=== send-mouse (motor)
```json
{"id":41,"cmd":"send-mouse","surface":7,"kind":"press","button":"left","col":12,"row":4,"mods":["shift"]}
{"id":41,"ok":true,"data":{}}
```
=== cmux-tui.service
```ini
[Unit]
Description=cmux-tui motor

[Service]
ExecStart=%h/.local/bin/cmux-tui server start
Restart=on-failure

[Install]
WantedBy=default.target
```
=== parity.md
```markdown
| Funktion | macOS-kilde | Motor | cmux-gtk | Status | Bevis |
|---|---|---|---|---|---|
| Split højre | Bonsplit | new-pane | layout.rs | grøn | skærmbillede 12, `cmux-tui list-workspaces` viser 2 ruder |
| Mus i vim | GhosttyKit | send-mouse | terminal_view.rs | rød | kommando findes ikke |
```
````

Typenavnene i Rust-tabben, formen på `send-mouse` og Zig-URL'en er skitser. De fastlægges mod `cmux-sdk`, `spec/commands.md` og `ziglang.org/download`, når koden skrives.

## Trin

```mermaid
flowchart LR
  f0["Fase 0<br/>toolchain, motor, baseline"] --> f1["Fase 1<br/>motor som tjeneste"]
  f1 --> m1["M1<br/>vindue + én terminal"]
  m1 --> m2["M2<br/>splits, faner, daglig brug"]
  m2 --> m3["M3<br/>notifikationer, palet, indstillinger"]
  m2 --> m4["M4<br/>browser og web-ruder"]
  m3 --> f3["Fase 3<br/>luk røde rækker, bevis"]
  m4 --> f3
```
*Rækkefølgen af faser og milepæle som flowchart. Bemærk at M2 er punktet, hvor cmux-gtk kan afløse den nuværende terminal i daglig brug; M3 og M4 afhænger ikke af hinanden og bygges parallelt af et agent-team, når M2 er færdig.*

```steps Fase 0 — toolchain og baseline
- [ ] `apt install clang libsqlite3-dev libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev`; Zig 0.16.0 til `~/.local/zig-0.16.0`
- [ ] `git submodule update --init --depth 1 ghostty`
- [ ] `cargo build --release -p cmux-tui` i `cmux-tui/`; notér fejl og rettelser
- [ ] `cargo test -p cmux-tui-core -p cmux-pty -p ghostty-vt`
- [ ] Kør `cmux-tui` i Ghostty: workspace, split, fane, genstart og gendannelse
- [ ] Byg og kør `cmux-tui/frontends/web` mod den lokale motor som levende reference for protokollen
- [ ] Skriv `docs/linux/parity.md`: én række pr. action og feature-familie i `spec/inventory.json` plus macOS-featurelisten
- [ ] Verifikation: `cmux-tui identify` svarer med `protocol: 12`; `parity.md` har ingen rækker med motor-status "ukendt"
```

```steps Fase 1 — motoren som fast tjeneste
- [ ] `scripts/linux/bootstrap.sh` og `install-user.sh`
- [ ] `cmux-tui.service` som `systemd --user`
- [ ] `scripts/linux/cmux`-shim for de verber, `skills/` og hooks bruger
- [ ] Claude Code-hooks sat op efter `cmux-tui/docs/agent-hooks.md`; Linux-udgave af `cmux-claude-wrapper`
- [ ] Verifikation: efter genstart er `systemctl --user is-active cmux-tui` "active", og en hook fra Claude Code giver en notifikationspost i `cmux-tui list-agents`
```

```steps M1 — vindue og én terminal
- [ ] Crate `cmux-gtk` i workspacet; `AdwApplication` med enkeltinstans
- [ ] `client.rs`: forbind, `identify`, `set-client-info`, `subscribe` med deltaer, genforbindelse
- [ ] `tree.rs`: snapshot fra `list-workspaces` + deltaer, `tree-changed` som fuld resync
- [ ] Sidebar med workspaces; valg skifter indhold
- [ ] `terminal_view.rs`: `attach-surface` i render-tilstand, tegn rækker og markør, tema fra serverens farver
- [ ] `keys.rs`: taster, tekst, IME, indsæt med `paste:true`
- [ ] Størrelse: px til celler, `resize-attached-view`, tag geometrien
- [ ] Skærmen "motoren svarer ikke" med genstart-knap
- [ ] Verifikation: `vim`, `htop` og `claude` kører korrekt i ét vindue; resize giver ingen forskudte rækker
```

```steps M2 — splits, faner, daglig brug
- [ ] `layout.rs`: split-træ til indlejrede `GtkPaned`, stabile split-id'er, `set-split-ratio` under træk
- [ ] Fanebjælke pr. rude: ny, luk, omdøb, flyt mellem ruder
- [ ] Fokus med tastatur i fire retninger; flash af fokuseret rude
- [ ] Scrollback med `read-scrollback`, markering med mus, kopiér, søg i terminal
- [ ] `send-mouse` og `send-focus` i `cmux-tui-core` med test, og videresendelse fra `terminal_view.rs`
- [ ] Workspaces: opret, luk, omdøb, træk-og-slip-rækkefølge, placering af nye
- [ ] Vinduets projektion gemmes med `put-frontend-projection`; flere vinduer
- [ ] Tom tilstand og "Åbn mappe som workspace"; `.desktop`-handling
- [ ] Verifikation: en hel arbejdsdag i cmux-gtk uden at åbne en anden terminal; luk og åbn GUI'en, alle terminaler er der stadig
```

```steps M3 — notifikationer, palet, indstillinger
- [ ] Notifikationsring på rude, fane og workspace-række; ulæst-tæller i headerbar
- [ ] Notifikationspanel; "gå til nyeste ulæste"; `ack-tab-notifications` ved visning
- [ ] `GNotification` med klik, der åbner den rigtige rude
- [ ] Agent-status i sidebar fra `list-agents`
- [ ] Kommandopalet med `nucleo`; alle actions fra `spec/inventory.json`
- [ ] Indstillingsvindue: genveje, font, tema, placering af nye workspaces
- [ ] SSH/remote: tilslutningsdialog og status
- [ ] Verifikation: Claude Code stiller et spørgsmål i et skjult workspace; GNOME viser notifikationen, og klik fører til ruden
```

```steps M4 — browser og web-ruder
- [ ] `browser_provider.rs`: start Google Chrome med remote debugging på loopback, `register-browser-provider`, hold mål synkroniseret
- [ ] `browser_view.rs`: frames, guarded mus og hjul, taster, tekstindsætning
- [ ] Omnibar: adresse, frem, tilbage, genindlæs, historik
- [ ] `web_pane.rs`: WebKitGTK til `webviews/` (diff) og `agent-chat/`
- [ ] Plugins og sidebar-plugins
- [ ] Verifikation: en agent kører `cmux-browser`-skillens snapshot-og-klik-flow mod en synlig browser-rude, og klikket ses i ruden
```

```steps Fase 3 — luk huller og bevis
- [ ] Hver rød række i `parity.md` lukkes med én commit pr. række
- [ ] `git fetch upstream && git merge upstream/main`; byg og test igen
- [ ] Ren kørsel: slet `~/.local/bin/cmux*` og `target/`, kør bootstrap + install, genstart
- [ ] Verifikation: alle rækker uden for non-goals er grønne med bevis; `cargo test` grøn for `cmux-gtk` og `cmux-tui-core`
```

## Risici

```callout risk Protokollen hedder "privat" og flytter sig
`spec/frontends.md` kalder protokol v12 en privat frontend-grænseflade, og upstream committer dagligt. En merge fra upstream kan ændre events, som `cmux-gtk` bygger på. Modtræk: brug `cmux-sdk` frem for håndskrevet JSON, kør frontend-testene efter hver merge, og merge i små bidder.
```

```callout risk Render-tilstand mangler mus og fokus
Spec'en siger, at render-tilstand ikke har mus- eller fokusinput, og at `send-mouse` og `send-focus` er påkrævede fremtidige primitiver. Uden dem virker mus ikke i vim, htop og tmux. De skal bygges i `cmux-tui-core` i forken, og `spec/inventory.json` skal opdateres, ellers fejler upstreams CI-kontrol. Fase 0 bekræfter først, om de er kommet til siden spec'en blev skrevet.
```

```callout risk Tegnehastighed med Pango
Et layout pr. række er enkelt, men fuldskærms-scroll i en stor rude kan blive langsomt i forhold til Ghosttys GPU-renderer. Måles i M1 med `cat` af en stor fil. Falder det under 60 billeder i sekundet i en rude på 200×60 celler, skiftes tegnelaget til glyf-atlas i `GtkGLArea`.
```

```callout risk Browser-udbyderen er skrevet til upstreams Chromium
`register-browser-provider` er lavet til cmux Browser, som selv er udbyderen. Kontrakten er dokumenteret og kræver kun et CDP-endpoint på loopback og en liste af mål, men det er uprøvet med en almindelig Chromium. Frames kommer som screencast via motoren, så skarphed og forsinkelse er dårligere end en indlejret webvisning. Afprøves som det første i M4, før resten af browser-UI'et bygges.
```

```callout risk Zig- og Ghostty-versioner
`ghostty-vt-sys` kræver Zig 0.16.0 præcist. Ghostty-forken (`manaflow-ai/ghostty`, gitlink `ef4f157`) bygges af upstreams Linux-CI, så fejl på denne maskine er sandsynligvis miljø og ikke kode.
```

```callout risk Funktioner bag upstreams konto
Cloud-VM'er og relays bruger Manaflows tjenester (`web/`, `workers/`, under BUSL-1.1). De virker kun med en upstream-konto. De tæller som grønne, hvis klienten virker mod upstreams tjeneste.
```

```callout warning Licens
Repoet er GPL-3.0-or-later (BUSL-1.1 for serverdelene). `cmux-gtk` bliver GPL-3.0-or-later. Forken må ændres og bruges frit; deles binærer med andre, skal kilden følge med.
```
