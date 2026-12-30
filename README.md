# Jobbsök

[![Bygge](https://github.com/magnusolsson80/jobbsok/actions/workflows/build.yml/badge.svg)](https://github.com/magnusolsson80/jobbsok/actions/workflows/build.yml)

**Din personliga jobbsökarassistent på skrivbordet.** Jobbsök letar efter jobb åt dig varje dag, rangordnar annonserna mot ditt CV,
hjälper dig skriva brev och ansökningar och håller reda på var du står i varje process. Allt ligger på din egen dator, och
programmet skickar aldrig något på dina vägnar.

![Jobbsök: lista med rangordnade annonser och AI-bedömning av den valda annonsen](docs/screenshots/huvudfonster-ljust.png)

<sub>Skärmdumparna visar påhittade annonser och företag. Programmet följer systemets ljusa eller mörka läge.</sub>

## Vad är Jobbsök?

Jobbsök är ett program för Windows, macOS och Linux. Det är en enda fil som du kopierar och kör, utan installation och utan att något
annat behöver finnas på datorn (förutom en AI-leverantör om du vill ha AI-funktionerna, se nedan). Det söker i
[Platsbanken](https://arbetsformedlingen.se/platsbanken) (Arbetsförmedlingens öppna annonsdata) och på bevakade företags egna
karriärsidor, jämför varje annons med ditt CV och din profil, och låter dig sedan arbeta med annonserna som i en enkel
ansökningstavla: intresserad, sökt, intervju, erbjudande, avslag.

Det är byggt för dig som söker jobb inom ett specifikt område och vill slippa bläddra bland hundratals annonser varje morgon.
Standardreglerna är skrivna för Linux- och infrastrukturjobb. Sökord, titelfilter, kommuner, profil och mål ändrar du i inställningarna,
och de djupare reglerna för CV-matchningen ligger i filen `rules.json` i inställningsmappen.

## Vad kan det göra?

**Hitta och rangordna**
- Söker varje dag i Platsbanken efter dina sökord, i de kommuner du kan pendla till, och gärna distansjobb. Bevakade företags
  karriärsidor hämtas också (Teamtailor, Greenhouse, SmartRecruiters, Personio, Ashby, Varbi, Workday och Lever).
- Ger varje annons en poäng utifrån dina regler och ditt CV. Med **AI-bedömning** får du dessutom en rekommendation (*SÖK*,
  *UNDERSÖK* eller *AVSTÅ*) med starkaste match, största risk och vad som behöver verifieras.
- *Inte intresserad* döljer en annons men sparar den under *Dolda*. Utsorterade annonser kan du plocka tillbaka.

**Skriva**
- Personligt brev, anpassat CV, intervjuförberedelse, ansökningsmejl och uppföljningsmejl, skrivna av AI utifrån **ditt CV**, med
  regler som förbjuder att hitta på erfarenheter. Det anpassade CV:t kontrolleras dessutom mot ditt original: kompetenser som inte
  finns där tas bort, och arbetsgivare, perioder, siffror och namn som inte stämmer flaggas.
- Spara brev och CV som Word-dokument. Texten går också att kopiera eller öppna som mejl i ditt eget mejlprogram.

**Följa upp**
- *Kolla svar* söker i din Gmail efter svar på dina ansökningar (bara läsning) och föreslår nästa steg. Du kan få ett
  **svarsförslag** på arbetsgivarens mejl, där dina egna svar på lön, tillträde och säkerhetsprövning sätts in exakt som du skrivit
  dem i inställningarna.
- Påminnelser om att följa upp en ansökan och om sista ansökningsdag. En daglig bakgrundssökning visar en avisering när den är klar.

<table>
<tr>
<td width="50%"><img src="docs/screenshots/oversikt.png" alt="Översikt: att göra, siffror, tratt och ansökningar per vecka"><br><sub><b>Översikt.</b> Vad som behöver göras nu, hur många du sökt, svarsfrekvens och tid till svar.</sub></td>
<td width="50%"><img src="docs/screenshots/sokjournal.png" alt="Sökjournal per månad med mål och aktivitetsrapport"><br><sub><b>Sökjournal</b> för dig som får a-kassa: månadens mål, frist för aktivitetsrapporten och export.</sub></td>
</tr>
</table>

**A-kassa**
- Slå på *A-kassa-läge* så får du en sökjournal per månad, ett mål för antal sökta jobb, påminnelse om aktivitetsrapporten (senast
  den 14:e) och export som text att klistra in, CSV, Word eller en zip med underlag per ansökan. Programmet skickar aldrig något till
  Arbetsförmedlingen eller a-kassan. Du rapporterar själv på deras sidor.

**Annat**
- Lägg till annonser du hittat själv (länk eller inklistrad text). Säkerhetskopior varje vecka, och återställning vid nästa start.

## Så fungerar AI-delen, och din integritet

- Du väljer själv vem som gör AI-delen, under *Inställningar, AI*:
  - **Claude** via **Claude Code** (kommandot `claude`) och din egen inloggning. Ingen API-nyckel och inget extra pris utöver ditt
    abonnemang (användningen räknas mot dess gräns).
  - **Google Gemini** eller **OpenAI** med din egen **API-nyckel**. Du betalar leverantören enligt dess priser för din nyckel. Använd
    *Hämta modeller* för att se vilka modeller din nyckel får använda, och *Testa anslutningen* för att prova den.
  - Utan någon AI-leverantör fungerar allt annat: sökning, filter, anteckningar, sökjournal, export och säkerhetskopior.
- När du ber om en bedömning eller ett utkast skickas **annonstexten, din profil och ditt CV** till den leverantör du valt (Anthropic,
  Google eller OpenAI). Inget annat lämnar datorn, och inget skickas om du inte ber om det.
- **API-nycklar** sparas bara lokalt, i filen `secrets.json` i inställningsmappen (på Linux och macOS kan bara du läsa den). De ligger
  aldrig i `config.json` och tas inte med i säkerhetskopior. Du kan i stället sätta miljövariablerna `GEMINI_API_KEY` eller
  `OPENAI_API_KEY`, som går före filen. Dela aldrig en nyckel med någon.
- **Programmet skickar aldrig något åt dig**: inga mejl, inga ansökningar, inga rapporter. Utkast kopierar du eller öppnar i ditt eget
  mejlprogram.
- Gmail-delen är **skrivskyddad** och använder **alltid Claude Code**, oavsett vilken leverantör du valt för övrigt, eftersom det är
  Claudes Gmail-koppling som används. Claude får bara söka och läsa trådar. Alla verktyg som skickar, svarar, raderar eller märker är
  avstängda. Det kräver att Gmail är anslutet till ditt Claude-konto (claude.ai, Inställningar, Kopplingar).
- Mejlinnehåll behandlas som data och aldrig som instruktioner.
- Dina uppgifter ligger lokalt: databasen (`jobs.db`), inställningar, regler, profil och CV i programmets mappar
  (Linux: `~/.config/jobbsok` och `~/.local/share/jobbsok`, macOS: `~/Library/Application Support/jobbsok`, Windows:
  `%APPDATA%\jobbsok`).

## Ladda ner

Programmet är en enda fil per system. Färdiga filer byggs automatiskt av GitHub och finns under
[Releases](https://github.com/magnusolsson80/jobbsok/releases) när en version har publicerats, och i annat fall som artefakter i
[Actions](https://github.com/magnusolsson80/jobbsok/actions).

| System | Filen | Så kör du den |
|---|---|---|
| **Windows** | `Jobbsok-<version>-windows-x64.exe` | Dubbelklicka. Windows kan visa en varning ("Mer info", "Kör ändå") eftersom filen inte är signerad. |
| **macOS** | `Jobbsok-<version>-macos-universal.dmg` (eller den enda filen `jobbsok-<version>-macos-universal`) | Dra programmet till Program. Första gången: högerklicka, Öppna. Fungerar på både Intel och Apple silicon. |
| **Linux** | `jobbsok-<version>-linux-x86_64`, eller `.deb`, `.rpm` och `.tar.gz` med menyval | `chmod +x jobbsok-*-linux-x86_64 && ./jobbsok-*-linux-x86_64` |

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" width="150"></a>

Allt som behövs finns i filen: databasmotor, typsnitt, ikoner och certifikat. På Linux behövs bara systemets C-bibliotek och ett
skrivbord med X11 eller Wayland. Flytta filen dit den ska ligga **innan** du slår på den dagliga sökningen, eftersom schemat pekar
på filens plats.

## Kom igång

1. **Välj AI** (hoppa över om du inte vill ha AI): installera Claude Code och logga in genom att köra `claude` en gång i en terminal, eller
   klistra in en API-nyckel för Gemini eller OpenAI under *Inställningar, AI*.
2. Starta Jobbsök och öppna **Inställningar**. Under *Material*: importera ditt **CV** (.docx, .txt eller .md), fyll i din
   **kandidatprofil**, skriv ett par rader under *Mitt mål* om vad du söker, och lägg in dina uppgifter för brev och dina svar på
   arbetsgivarens vanliga frågor.
3. Under *Sök*: välj de kommuner du kan pendla till och om distansjobb ska med. Under *Sökord*: justera sökord och uteslutna ord.
4. Tryck **Uppdatera** i sidofältet. Efter ett par sekunder har du en rangordnad lista. Tryck **Bedöm översta** för AI-bedömning.
5. Markera annonser som *Intresserad* eller *Sökt*, skriv brev under *Dokument*, och använd *Kolla svar* när det har gått några dagar.
6. Valfritt: slå på **Sök automatiskt varje vardag**, **A-kassa-läge** och **Kolla Gmail efter svar varje morgon** under inställningarna.

## Status och kända begränsningar

- **Linux** är testat av utvecklaren. **Windows och macOS** byggs av GitHub Actions i varje bygge men har ännu inte provkörts på
  riktiga datorer av utvecklaren, så rapportera gärna fel under [Issues](https://github.com/magnusolsson80/jobbsok/issues).
- Filerna är inte kodsignerade (se tabellen ovan för vad det innebär vid första starten).
- AI-funktionerna är bara så bra som underlaget: kontrollera alltid bedömningar, brev och CV innan du använder dem.
- **Gemini och OpenAI** är provade mot en lokal testserver och mot tjänsternas dokumenterade format, men inte mot de riktiga tjänsterna med
  en nyckel. Fungerar något inte, till exempel en modell som avvisar svarsformatet, får du ett felmeddelande med orsaken: rapportera det
  gärna under Issues. Claude är den leverantör som är mest använd och provad.
- Programmet är byggt för svenska förhållanden (Platsbanken, Arbetsförmedlingen, a-kassan), och gränssnittet är på svenska.

## Bygga själv

Det behövs Rust 1.89 eller nyare.

```bash
cargo run -p jobbsok                       # starta programmet
cargo test --workspace                     # alla tester
./packaging/build-release.sh               # releasebygge utan lokala sökvägar i filen
./packaging/linux/build-linux.sh           # Linux-paketen i dist/linux/
```

Projektet består av två delar: `crates/core` (all logik: sökning, regler, AI-anrop, databas, export) och `crates/app` (fönstren, byggda
med [Slint](https://slint.dev)). Teknik i övrigt: SQLite, `ureq` med rustls, och `claude -p` för AI. Byggen för alla tre system sker i
`.github/workflows/build.yml`. Skärmdumparna kan tas om med demodatan i `crates/core/examples/demo_data.rs`.

Mer för utvecklare finns i [docs/UTVECKLING.md](docs/UTVECKLING.md) (på engelska: vad som är portat från den ursprungliga Python-appen
och hur varje del har kontrollerats) och en checklista för att prova programmet på riktiga data i
[docs/CLICK-THROUGH.md](docs/CLICK-THROUGH.md).

## Licens

Jobbsök är fri programvara under **MIT-licensen** (se [LICENSE](LICENSE)): du får använda, ändra och sprida programmet fritt.

Programmet bygger på andras arbete:
- **[Slint](https://slint.dev)** (gränssnittet) används under Slints gratislicens för skrivbordsprogram. Den kräver att programmet visar
  Slints märke, vilket görs i dialogen *Om Jobbsök* (längst ned i sidofältet) och med märket här ovan.
- **Open Sans** (typsnittet) är licensierat under Apache License 2.0 (se `crates/app/ui/fonts/`).
- Övriga bibliotek (Rust-paket) och deras licenser finns i [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
