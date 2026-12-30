# Trying Jobbsök (Rust) on your real data

The Rust app reads and writes the same files as the Python app (`~/.local/share/jobbsok/jobs.db`, `~/.config/jobbsok/*`).
So **do not run both on the real data at the same time**, and try it on a copy first.

## 1. Set up a safe trial (copy of your data)

```bash
mkdir -p ~/jobbsok-trial/data ~/jobbsok-trial/config
cp ~/.local/share/jobbsok/jobs.db ~/jobbsok-trial/data/
cp ~/.config/jobbsok/{config.json,rules.json,profile.csv,cv.txt,brevmall.txt} ~/jobbsok-trial/config/
```

The Linux build is one file. Copy it and start it against the copy:

```bash
cp dist/linux/jobbsok-2.0.0-linux-x86_64 ~/jobbsok-trial/jobbsok
JOBSOK_DATA_DIR=~/jobbsok-trial/data JOBSOK_CONFIG_DIR=~/jobbsok-trial/config JOBSOK_NO_AUTO=1 ~/jobbsok-trial/jobbsok
```

`JOBSOK_NO_AUTO=1` stops the search that normally runs at start if the last one is old.

What still touches your real accounts during the trial (all read-only on the mail side):
searching Platsbanken, assessments and drafts through your Claude login, and the Gmail check (Claude may only search and read).
**Do not switch on "Sök automatiskt varje vardag" during the trial.** The scheduler is system-wide, not per folder, and would
point at your real data.

## 2. Click through, window by window

Tick each line. "Expect" is what should happen; anything else is a bug worth telling me about.

**Main window**
- [ ] Nya jobb and Min lista show the same counts as the Python app (compare side by side). Expect: identical numbers.
- [ ] Filters Alla / Bra / Nya / Dolda / Utsorterade and the search box. Expect: lists change at once.
- [ ] Open an ad. Expect: formatted text (bold headings, bullets), score badge, buttons for the stage.
- [ ] **Inte intresserad**. Expect: the ad leaves Nya jobb and appears under Dolda; "Visa igen" brings it back.
- [ ] Intresserad, Sökt, Intervju, Avslag on a test ad. Expect: it moves in Min lista; the "Ansökt" row (date + channel) appears
      for Sökt and later; edit the date, press Spara.
- [ ] Type a note. Expect: it is still there after you select another ad and come back.

**Uppdatera** (real search, about 25 seconds)
- [ ] Press it. Expect: progress text, then "Klar: N annonser". Numbers close to the Python app's.
- [ ] Avbryt during a search. Expect: it stops with a message and nothing is lost.

**Bedöm med AI / Bedöm översta**
- [ ] One ad. Expect: after about 20 seconds a panel with SÖK/UNDERSÖK/AVSTÅ, strength, risk, "Att verifiera".
- [ ] Bedöm översta. Expect: progress "n/N"; stops with a clear message if Claude is logged out or the limit is reached.

**AI-leverantörer (Gemini och OpenAI, om du har en nyckel)**
- [ ] Inställningar > AI > Google Gemini (eller OpenAI): klistra in nyckeln, Hämta modeller, välj en, Testa anslutningen.
      Expect: "... fungerar (modell …)". Fel nyckel ska ge "API-nyckeln avvisades …".
- [ ] Spara, och gör sedan en Bedöm med AI och ett brev. Expect: samma sorts resultat som med Claude (poäng, rekommendation, text).
- [ ] Kontrollera att `secrets.json` bara kan läsas av dig (`ls -l ~/.config/jobbsok/secrets.json` ska visa `-rw-------`) och att den
      inte finns i en säkerhetskopia.
- [ ] Kolla svar (Gmail) med Gemini valt. Expect: det går ändå, eftersom Gmail alltid använder Claude Code.
- [ ] Terminalverktyget: `GEMINI_API_KEY=... cargo run -p jobbsok-core --example llm_check -- gemini` skriver ut modeller och ett testsvar.

**Dokument (Brev / Intervju / Anpassat CV / Ansökningsmejl / Uppföljning)**
- [ ] Skapa a letter. Expect: text in the ad's language, ends with "Vänliga hälsningar," and your name; edit it, switch tab and back:
      the edit is kept.
- [ ] Anpassat CV. Expect: amber warnings only for things that really are not in your CV. Spara som Word: open the file in Word or
      LibreOffice (A4, CV about two pages).
- [ ] Ansökningsmejl and Uppföljning. Expect: reference/signature added by the app; **Öppna som mejl** opens your mail program with
      the text filled in. **Nothing is sent by the app.**
- [ ] Kopiera. Expect: the text is on the clipboard (paste somewhere). If it fails on your desktop, tell me which one.

**Gmail (Kolla svar, per ad and for all)**
- [ ] Press it on an ad in Sökt. Expect: "Svar i Gmail" shows the latest reply (or "Inget svar hittat"). Confirmations are not
      marked as new.
- [ ] A reply that is an interview or rejection. Expect: a "Flytta till …" button; "Öppna i Gmail" opens the right thread.
- [ ] **Skriv svarsförslag**. Expect: a window with To, Subject and an editable text. Your three saved answers appear exactly as
      written in Settings; unknown things show as `[fyll i: …]`. Check your Gmail afterwards: **no sent mail, no draft, no label.**

**Lägg till annons**
- [ ] Paste a link and press Hämta text (try a Teamtailor/Greenhouse page, then a LinkedIn link). Expect: text is fetched, or a
      clear message asking you to paste it.
- [ ] Lägg till with title and employer empty. Expect: Claude reads them out; the ad appears first in Nya jobb.

**Översikt**
- [ ] Expect: "Att göra nu" (replies, follow-ups, deadlines), your numbers, funnel, weekly bars; clicking a to-do opens the ad.

**Sökjournal** (only with A-kassa mode on)
- [ ] Month navigation, goal bar and the "inskickad" switch. Lägg till aktivitet and Ta bort.
- [ ] Kopiera text, CSV, Word and Underlag (zip). Expect: files open; compare with what the Python app produces for the same month.

**Inställningar**
- [ ] Every tab opens; Spara without changes. Expect: no key or value in `config.json` is lost or changed; a few new keys with
      default values may be added (compare with `diff` against your copy).
- [ ] Välj CV… with a .docx. Expect: "importerat (N tecken)".
- [ ] Kontrollera (Claude status). Expect: "Claude Code är inloggat".
- [ ] Säkerhetskopia: Kopiera nu, then Återställ från kopia… with that file. Expect: a warning box in the window, then
      "Klart. Stäng och starta …"; after restarting, the data is as in the copy.
- [ ] **Your goal text** ("Mitt mål" on the Material tab) is empty in the Rust app. Paste your own, or assessments use a generic goal.

**Background run** (safe to try on the trial copy)
```bash
JOBSOK_DATA_DIR=~/jobbsok-trial/data JOBSOK_CONFIG_DIR=~/jobbsok-trial/config ~/jobbsok-trial/jobbsok --search
```
- [ ] Expect: a line like "121 annonser, 2 nya" and a desktop notification; reminders in a second notification if something is due.

## 3. What has NOT been run (be extra careful)
- macOS and Windows: written and syntax-checked only. The first CI run will probably find small problems.
- Buttons that open file dialogs and the clipboard were not clicked by me, only the code behind them.
- Workday career pages (parsing is tested, not against a live company).
- The macOS/Windows scheduler (launchd, Task Scheduler) and desktop notifications on those systems.

## 4. Switching for real, and going back

Switch only when the trial looks right.

1. In the **Python app**: Inställningar > Material > Kopiera nu (a backup you can restore from either app).
2. Turn off the Python timer and remove the Python install: `./install.sh --uninstall` in the Python project folder.
3. Put the single file where it will stay (for example `~/.local/bin/jobbsok`), or install the `.rpm`/`.deb`, which also add a menu entry.
4. Start `jobbsok`, paste your goal text in Settings, then switch on "Sök automatiskt varje vardag".
5. **Going back:** restore the backup from step 1 in the Python app (Inställningar > Material > Återställ från kopia…).
   Backups made by the Rust app also open in the Python app.
