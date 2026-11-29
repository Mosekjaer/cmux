# cmux på Linux

Mål: cmux kører som daglig driver på denne maskine (Ubuntu 26.04, GNOME på Wayland, AMD GPU, x86_64) med samme funktioner som macOS-appen, og alt er bygget fra forken `Mosekjaer/cmux`. GUI'en er en ny GTK4-frontend, `cmux-gtk`, oven på den Rust-motor, der allerede ligger i repoet.

Færdig betyder: paritetsmatricen i `docs/linux/parity.md` har ingen røde rækker uden for non-goals, hver grøn række har en kommando eller et skærmbillede som bevis, og en ren `scripts/linux/bootstrap.sh && scripts/linux/install-user.sh` giver en cmux, der starter fra GNOME's app-oversigt efter genstart.

## Status

Fase 0 og 1 er færdige, og M1 til M4 er delvist bygget. Den målte status pr. funktion står i `docs/linux/parity.md`; listen her er kun det korte overblik.

| Del | Status |
|---|---|
| Fase 0: toolchain, motor bygget fra forken | Færdig. `cmux-tui` bygger og kører; motorens egen testsuite er ikke kørt på maskinen |
| Fase 1: motor som `systemd --user`, installer, `.desktop` | Færdig. Claude Code-hooks installeret i `~/.claude/settings.json` |
| M1: vindue og terminal | Færdig |
| M2: splits, faner, daglig brug | Færdig, undtagen bracketed paste i motoren (flerlinjet indsætning bekræftes i en dialog) |
| M3: notifikationer, palet, indstillinger | Færdig: notifikationer, palet, indstillinger (tema, skrift, genveje), SSH-vinduer |
| M4: browser og web-ruder | Browser-ruder via Google Chrome. Ændringsvisning og agent-chat er bygget som GTK-visninger, ikke web-ruder. Plugins virker |
| Fase 3: luk huller og bevis | I gang. Hver række i `docs/linux/parity.md` har bevis; fletning med upstream og ren geninstallation mangler |
| Tilføjet på Linux | Claude-konto pr. workspace |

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

**Motoren er lavet til flere frontends.** Det offentlige resource-API (`cmux.protocol/2`, `cmux-tui/spec/resource-api-v2.md`) giver en frontend alt, hvad den skal bruge: en strøm af sessionens træ som snapshot og deltaer, og pr. terminal en strøm af færdige, stylede tekstrækker. Frontend'en tegner rækkerne og sender taster og mus tilbage; der kører ingen terminalemulator i GUI'en. `cmux-tui/bindings/rust` er et typet Rust-SDK til API'et, og `cmux-tui/frontends/web` er en referenceklient i React.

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

```callout decision Det offentlige API via cmux-sdk, ikke den private frontend-protokol
`cmux-gtk` bruger `cmux.protocol/2` gennem `cmux-sdk`. Den private v12-protokol i `spec/frontends.md` bruges kun til browser-udbyderen, som ikke findes i det offentlige API. SDK'et er blokerende, så det kører på egne tråde: én for sessionens hændelser, én for kommandoer i rækkefølge, og én pr. tilsluttet terminal eller browser.
```

```callout decision SDK'et ignorerer ukendte felter
Motoren sender felter, SDK'et i samme commit ikke kender (`graphics`, `history_epoch`, `read_by`), og SDK'et afviste hele strømmen på dem. I forken ignoreres ukendte felter, så en lidt nyere motor ikke kobler GUI'en af. Det er en bevidst afvigelse fra upstream og står i `docs/linux/parity.md`.
```

```callout decision M3 og M4 blev bygget af én, ikke af et agent-team
Notifikationer, palet og browser hænger alle i `window.rs` og den samme tilstand, så to forfattere ville have redigeret de samme funktioner. De resterende dele (indstillinger, WebKitGTK-rude, SSH-dialog) er adskilte filer og egner sig til et team.
```

```callout decision Terminaler tegnes fra serverens render-rækker
Første version tegner med Pango og cairo i en `GtkDrawingArea`. Bliver scroll-hastigheden for lav i store ruder, skiftes tegnelaget til et glyf-atlas i `GtkGLArea` uden at ændre protokolsiden. Mus sendes med `terminal.input.mouse`, som findes i det offentlige API; et træk er altid en lokal markering.
```

```callout decision Browser-ruder kører i Chromium via motoren, ikke i WebKitGTK
Motoren viser browser-ruder ved at streame frames fra en CDP-udbyder og tage mus og taster retur. `cmux-gtk` starter Chrome headless med remote debugging og melder den til med `register-browser-provider`. Det er afprøvet: en fane med `example.com` vises i ruden. Så ejer motoren browseren, og agenternes browser-automation virker på præcis de faner, man ser. En indlejret WebKitGTK-visning ville være usynlig for motoren og dermed for agenterne. WebKitGTK bruges kun til de lokale HTML-visninger (`webviews/` til diff, `agent-chat/`).
```

```callout decision Eget navn: Limux
Appen hedder "Limux" med app-id `com.mosekjaer.Limux`, så den ikke forveksles med upstreams cmux i app-oversigten, i notifikationer eller i fejlrapporter. Binæren hedder `limux`. Motoren og dens CLI beholder navnet `cmux-tui`, og crate-mappen hedder fortsat `cmux-gtk`, så merges fra upstream ikke rammer omdøbte stier. Navnet står ét sted (`APP_ID` og `APP_NAME` i `main.rs`) og `.desktop`-filen.
```

```callout decision Browser-ruder bruger den installerede Google Chrome
Udbyderen starter `/usr/bin/google-chrome` med egen profilmappe under `~/.local/share/limux/chrome-profile`, så den ikke deler cookies eller faner med den daglige browser. Der installeres ingen separat Chromium.
```

```callout decision cmux-tui er CLI'en; en shim dækker macOS-verberne
Swift-CLI'en taler macOS-appens socket og bygges ikke. `cmux-tui`-binæren er CLI på Linux (`cmux-tui/spec/cli.md`). Hvor skills og hooks kalder `cmux notify`, `cmux identify` og lignende, oversætter `scripts/linux/cmux` til de tilsvarende `cmux-tui`-kommandoer. Swift-toolchainen installeres ikke.
```

```callout decision Ændringsvisning og agent-chat er GTK-visninger, ikke web-ruder
macOS-appens diff-viser er en Rust-sidevogn plus en web-app, og agent-chatten er en Bun-server; begge taler med Swift-appens socket gennem `cmux`-CLI'en, som ikke findes på Linux. I stedet læser `window/changes.rs` `git status` og `git diff HEAD` direkte, og `window/chat.rs` følger Claudes egen samtalefil og skriver prompter ind i terminalen. Prisen: ingen review-kommentarer eller staging i diffen, og chatten kender kun Claude Code.
```

```callout decision Rulning og søgning sker i Limux
Motoren ruller kun sine egne indbyggede visninger; en klient, der får færdige rækker, får hverken hjul eller `terminal.viewport.scroll` at se. `terminal.rs` henter derfor historikken med `terminal.history.read` og tegner den selv, og søgningen bygger på samme rækker.
```

```callout decision Claude-konto pr. workspace ligger i motorens claude-wrapper
En konto er en profilmappe (`CLAUDE_CONFIG_DIR`). Limux gemmer valget i `~/.config/cmux-tui/claude-accounts.json`, og motorens `claude`-shim slår det op for den kaldende terminals workspace. Dermed gælder valget også, når vinduet er lukket, og en terminal, der selv sætter variablen, beholder sin egen. Det kostede en lille ændring i upstream-kode (`claude_account.rs`).
```

```callout decision Cloud-VM'er bygges ikke
De kræver en konto hos upstreams hostede tjeneste, så der er hverken noget at bygge imod eller teste.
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
+ scripts/linux/com.mosekjaer.Limux.desktop                # app-oversigt, "Åbn mappe i Limux"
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
- [x] `apt install clang libsqlite3-dev libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev`; Zig 0.16.0 til `~/.local/zig-0.16.0`
- [x] `git submodule update --init --depth 1 ghostty`
- [x] `cargo build --release -p cmux-tui` i `cmux-tui/`; notér fejl og rettelser
- [ ] `cargo test -p cmux-tui-core -p cmux-pty -p ghostty-vt`
- [ ] Kør `cmux-tui` i Ghostty: workspace, split, fane, genstart og gendannelse
- [ ] Byg og kør `cmux-tui/frontends/web` mod den lokale motor som levende reference for protokollen
- [x] Skriv `docs/linux/parity.md`: én række pr. action og feature-familie i `spec/inventory.json` plus macOS-featurelisten
- [ ] Verifikation: `cmux-tui identify` svarer med `protocol: 12`; `parity.md` har ingen rækker med motor-status "ukendt"
```

```steps Fase 1 — motoren som fast tjeneste
- [x] `scripts/linux/bootstrap.sh` og `install-user.sh`
- [x] `cmux-tui.service` som `systemd --user`
- [ ] `scripts/linux/cmux`-shim for de verber, `skills/` og hooks bruger
- [x] Claude Code-hooks sat op med `cmux agent hook install claude` (wrapperen `cmux-claude-wrapper` er ikke bygget)
- [ ] Verifikation: efter genstart er `systemctl --user is-active cmux-tui` "active", og en hook fra Claude Code giver en notifikationspost i `cmux-tui list-agents`
```

```steps M1 — vindue og én terminal
- [x] Crate `cmux-gtk` i workspacet; `AdwApplication` med enkeltinstans
- [x] `backend.rs`: forbind via `cmux-sdk`, `session.events` med snapshot og deltaer, genforbindelse
- [x] `model.rs`: snapshot + deltaer fra `session.events`
- [x] Sidebar med workspaces; valg skifter indhold
- [x] `terminal.rs`: `terminal.attach`, tegn rækker og markør, farver fra serveren
- [x] `keys.rs`: taster, tekst, IME, indsæt med `paste:true`
- [x] Størrelse: px til celler, `resize-attached-view`, tag geometrien
- [x] Skærmen "motoren svarer ikke" med genstart-knap
- [ ] Verifikation: `vim`, `htop` og `claude` kører korrekt i ét vindue; resize giver ingen forskudte rækker
```

```steps M2 — splits, faner, daglig brug
- [x] Split-træ til indlejrede `GtkPaned` i `window.rs`, `pane.split_ratio.set` under træk
- [x] Fanebjælke pr. rude: ny, luk, omdøb, flyt mellem ruder
- [x] Fokus med tastatur i fire retninger (ingen flash af fokuseret rude)
- [x] Scrollback fra `terminal.history.read`, markering med mus, kopiér, søg i terminal
- [x] Mus til terminalprogrammer med motorens `terminal.input.mouse` (ingen ændring i `cmux-tui-core`)
- [x] Workspaces: opret, luk, omdøb, træk-og-slip-rækkefølge (placering af nye kan ikke vælges)
- [x] Flere vinduer på samme session (vinduets projektion gemmes ikke)
- [x] Tom tilstand og "Åbn mappe som workspace"; `.desktop`-handling
- [ ] Verifikation: en hel arbejdsdag i cmux-gtk uden at åbne en anden terminal; luk og åbn GUI'en, alle terminaler er der stadig
```

```steps M3 — notifikationer, palet, indstillinger
- [x] Notifikationsring på rude, fane og workspace-række; ulæst-tæller i headerbar
- [x] Notifikationspanel; "gå til nyeste ulæste"; `ack-tab-notifications` ved visning
- [x] `GNotification` med klik, der åbner den rigtige rude
- [x] Agent-status i sidebar fra `list-agents`
- [x] Kommandopalet med delsekvens-match over vinduets handlinger og workspaces (ikke `nucleo`, ikke hele `spec/inventory.json`)
- [x] Indstillingsvindue: genveje, font, tema
- [x] SSH/remote: tilslutningsdialog, fjernsession i eget vindue
- [ ] Verifikation: Claude Code stiller et spørgsmål i et skjult workspace; GNOME viser notifikationen, og klik fører til ruden
```

```steps M4 — browser og web-ruder
- [x] `browser_provider.rs`: start Google Chrome med remote debugging på loopback, `register-browser-provider`, hold mål synkroniseret
- [x] `browser.rs`: frames, guarded mus og hjul, taster, tekstindsætning (kun navigation er testet)
- [x] Adresselinje: adresse eller søgning, frem, tilbage, genindlæs (ingen historik-forslag)
- [x] Ændringsvisning og agent-chat som GTK-visninger (`window/changes.rs`, `window/chat.rs`), se beslutning
- [x] Plugins og sidebar-plugins
- [ ] Verifikation: en agent kører `cmux-browser`-skillens snapshot-og-klik-flow mod en synlig browser-rude, og klikket ses i ruden
```

```steps Fase 3 — luk huller og bevis
- [x] Rækkerne i `parity.md` lukket, én commit pr. funktion
- [ ] `git fetch upstream && git merge upstream/main`; byg og test igen
- [ ] Ren kørsel: slet `~/.local/bin/cmux*` og `target/`, kør bootstrap + install, genstart
- [ ] Verifikation: alle rækker uden for non-goals er grønne med bevis; `cargo test` grøn for `cmux-gtk` og `cmux-tui-core`
```

## Risici

```callout risk Protokollen hedder "privat" og flytter sig
`spec/frontends.md` kalder protokol v12 en privat frontend-grænseflade, og upstream committer dagligt. En merge fra upstream kan ændre events, som `cmux-gtk` bygger på. Modtræk: brug `cmux-sdk` frem for håndskrevet JSON, kør frontend-testene efter hver merge, og merge i små bidder.
```

```callout risk Tegnehastighed med Pango
Et layout pr. række er enkelt, men fuldskærms-scroll i en stor rude kan blive langsomt i forhold til Ghosttys GPU-renderer. Måles i M1 med `cat` af en stor fil. Falder det under 60 billeder i sekundet i en rude på 200×60 celler, skiftes tegnelaget til glyf-atlas i `GtkGLArea`.
```

```callout risk Browser-ruder er et billede af en side
Frames kommer som screencast fra Chrome via motoren. Ruden får sidens pixels i rudens størrelse, men tekstmarkering, kontekstmenu, downloads og filvalg i siden findes ikke, og forsinkelsen er højere end i en indlejret webvisning. Kun adresselinje-navigation er verificeret; klik, hjul og taster sendes, men er ikke testet mod en rigtig side.
```

```callout risk Markør efter resize i bash
Når en rude med bash bliver smallere, står markøren ca. 13 kolonner for langt til venstre indtil næste tastetryk. Motoren rapporterer selv den kolonne, og en bash uden shell-integration har ikke fejlen. Årsagen ligger i samspillet mellem readlines gentegning og Ghosttys shell-integration og er ikke fundet.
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

## Åbne spørgsmål

```questions
- Skal upstream flettes ind nu (`git merge upstream/main`), eller først når noget derfra mangler?
  - Vent til der er brug for noget
  - Flet nu og kør testene igen
```
