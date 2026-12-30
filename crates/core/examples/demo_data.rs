//! Fills a data folder with made-up ads, stages and replies, for screenshots and demos (no real people or companies).
//! Usage: JOBSOK_DATA_DIR=... JOBSOK_CONFIG_DIR=... cargo run -p jobbsok-core --example demo_data
use chrono::{Duration, Local};
use jobbsok_core::{config, paths, profile, store::Job, Store};
use rusqlite::{params, Connection};
use serde_json::json;

struct Ad { id: &'static str, title: &'static str, employer: &'static str, city: &'static str, geo: &'static str, score: i64, fmt: &'static str, days_ago: i64 }

const ADS: [Ad; 10] = [
    Ad { id: "demo-1", title: "Systemtekniker Linux", employer: "Nordlund Drift AB", city: "Helsingborg", geo: "Skåne", score: 82, days_ago: 1,
         fmt: "# Om tjänsten\n\nNordlund Drift levererar driftstjänster till industri och offentlig sektor i Skåne. Vi söker en erfaren Linux-tekniker till vårt driftteam.\n\n# Dina arbetsuppgifter\n\n- Drift och förvaltning av RHEL- och Ubuntu-miljöer\n- Automation med Ansible och Git\n- Säkerhetshärdning enligt CIS\n- Felsökning och andra linjens support\n\n# Vi söker dig som har\n\n- Flerårig erfarenhet av Linux i driftmiljö\n- Erfarenhet av Ansible, Bash och Python\n- God samarbetsförmåga och svenska i tal och skrift\n\n# Så ansöker du\n\nSkicka CV och personligt brev via formuläret. Vi intervjuar löpande." },
    Ad { id: "demo-2", title: "DevOps-ingenjör", employer: "Kullagret Teknik AB", city: "Lund", geo: "Skåne", score: 78, days_ago: 2, fmt: "# Om tjänsten\n\nVi bygger en plattform för våra utvecklingsteam och söker en DevOps-ingenjör.\n\n- CI/CD, containrar och Terraform\n- Drift av Linux-servrar" },
    Ad { id: "demo-3", title: "Plattformsingenjör (Kubernetes)", employer: "Brofjorden Digital AB", city: "Malmö", geo: "Skåne", score: 71, days_ago: 2, fmt: "# Om tjänsten\n\nPlattformsteamet ansvarar för vår Kubernetes-miljö.\n\n- Kubernetes, Helm och GitOps\n- Observability" },
    Ad { id: "demo-4", title: "Automationsingenjör Ansible", employer: "Landskronaverken Energi", city: "Landskrona", geo: "Skåne", score: 80, days_ago: 3, fmt: "# Om tjänsten\n\nAutomation av serverdrift med Ansible och Git.\n\n- Linux, Ansible, Python" },
    Ad { id: "demo-5", title: "Site Reliability Engineer", employer: "Fjällvinden Cloud AB", city: "", geo: "Distans", score: 74, days_ago: 3, fmt: "# Om tjänsten\n\nHelt distans. Du arbetar med tillförlitlighet och drift av molntjänster.\n\n- Linux, övervakning, felsökning" },
    Ad { id: "demo-6", title: "Driftspecialist Unix/AIX", employer: "Öresund Försäkring AB", city: "Malmö", geo: "Skåne", score: 69, days_ago: 4, fmt: "# Om tjänsten\n\nDrift av vår Unix-miljö (AIX och Linux).\n\n- AIX, Linux, skript" },
    Ad { id: "demo-7", title: "IT-tekniker, andra linjen", employer: "Helsingborgs Hamn AB", city: "Helsingborg", geo: "Skåne", score: 64, days_ago: 5, fmt: "# Om tjänsten\n\nAndra linjens support för hamnens IT.\n\n- Windows, Linux, nätverk" },
    Ad { id: "demo-8", title: "Systemutvecklare Python", employer: "Pilsåkra Software AB", city: "Malmö", geo: "Skåne", score: 61, days_ago: 6, fmt: "# Om tjänsten\n\nBackend i Python och PostgreSQL.\n\n- Python, REST, SQL" },
    Ad { id: "demo-9", title: "Säkerhetsarkitekt", employer: "Kärnan Säkerhet AB", city: "Lund", geo: "Skåne", score: 58, days_ago: 7, fmt: "# Om tjänsten\n\nArkitektur och riktlinjer för informationssäkerhet.\n\n- Risk, arkitektur, ISO 27001" },
    Ad { id: "demo-10", title: "Nätverksspecialist", employer: "Skåne Fiber AB", city: "Ängelholm", geo: "Skåne", score: 52, days_ago: 8, fmt: "# Om tjänsten\n\nDrift och utbyggnad av stomnätet.\n\n- Routing, BGP, fiber" },
];

fn main() {
    let store = Store::open(&paths::db_path()).unwrap();
    let now = Local::now();
    let jobs: Vec<Job> = ADS.iter().map(|a| Job {
        id: a.id.into(), title: a.title.into(), employer: a.employer.into(), city: a.city.into(), region: "Skåne län".into(), employment: "Tillsvidare".into(),
        published: (now - Duration::days(a.days_ago)).format("%Y-%m-%d 08:00").to_string(), url: format!("https://example.org/annons/{}", a.id), term: "linux".into(),
        geo: a.geo.into(), status: if a.score >= 70 { "BEHÅLL" } else { "MANUELL KONTROLL" }.into(),
        reason: "Matchar CV: Linux, Ansible; ingen tydlig formell spärr.".into(), score: a.score, description: a.fmt.replace("# ", "").replace("- ", "").into(),
        deadline: (now + Duration::days(20)).format("%Y-%m-%d").to_string(), description_fmt: a.fmt.into(), source: "platsbanken".into(), ..Default::default()
    }).collect();
    let run = store.start_run().unwrap();
    store.finish_run(run, &jobs, 0).unwrap();
    // a second, later run so that "Nya" has something in it
    let run2 = store.start_run().unwrap();
    store.finish_run(run2, &jobs, 0).unwrap();

    store.save_ai("demo-1", &json!({"source_quality": "Fullständigt", "score": 86, "match": "Hög", "category": "Kärnjobb", "blocker": "Nej", "recommendation": "SÖK",
        "strength": "Linux-drift, Ansible och säkerhetshärdning är precis det rollen kräver, och din erfarenhet av stora serverparker väger tungt.",
        "risk": "Annonsen nämner jourtjänst som inte framgår av din profil.", "profile_gap": "", "why_now": "Tjänsten är nyligen utlagd och intervjuer sker löpande.",
        "reason": "Praktiskt tekniskt arbete nära teknik och produkt i pendlingsavstånd, med tydlig koppling till dina starkaste områden.", "_model": "sonnet"})).unwrap();
    store.save_ai("demo-4", &json!({"source_quality": "Fullständigt", "score": 83, "match": "Hög", "category": "Kärnjobb", "blocker": "Nej", "recommendation": "SÖK", "strength": "Ansible och Linux i kärnan av rollen.",
        "risk": "Energibranschen är ny för dig.", "profile_gap": "", "why_now": "Sista ansökningsdag närmar sig.", "reason": "Stark matchning på automation och drift.", "_model": "sonnet"})).unwrap();
    store.save_ai("demo-2", &json!({"source_quality": "Delvis", "score": 70, "match": "Medel", "category": "Närliggande", "blocker": "Osäker", "recommendation": "UNDERSÖK", "strength": "Linux och containrar.",
        "risk": "Kravet på Terraform i produktion är oklart i din profil.", "profile_gap": "Terraform i produktion", "why_now": "", "reason": "Intressant men ett viktigt krav behöver verifieras.", "_model": "sonnet"})).unwrap();

    // pipeline: some applications with dates spread over the last weeks
    let db = Connection::open(paths::db_path()).unwrap();
    let mark = |id: &str, stages: &[(&str, i64)]| {
        for (stage, days) in stages {
            let at = (now - Duration::days(*days)).format("%Y-%m-%dT09:30:00").to_string();
            db.execute("INSERT INTO stage_events(job_id, stage, at) VALUES (?,?,?)", params![id, stage, at]).unwrap();
            db.execute("UPDATE jobs SET user_state=?, stage_at=? WHERE id=?", params![stage, at, id]).unwrap();
        }
    };
    // extra ads that are already in "Min lista"
    let extra: Vec<(&str, &str, &str, &str)> = vec![("demo-11", "Linuxingenjör", "Vattenfallet Nät AB", "Malmö"), ("demo-12", "Systemtekniker", "Rosendal Data AB", "Lund"),
        ("demo-13", "Driftingenjör", "Kronborg Logistik AB", "Helsingborg"), ("demo-14", "Infrastrukturspecialist", "Sundsvall Energi AB", "Malmö"), ("demo-15", "IT-driftansvarig", "Falsterbo Maskin AB", "Trelleborg")];
    let more: Vec<Job> = extra.iter().map(|(id, t, e, c)| Job { id: (*id).into(), title: (*t).into(), employer: (*e).into(), city: (*c).into(), region: "Skåne län".into(), url: format!("https://example.org/annons/{id}"),
        geo: "Skåne".into(), status: "BEHÅLL".into(), reason: "Matchar CV.".into(), score: 66, published: (now - Duration::days(20)).format("%Y-%m-%d 08:00").to_string(), description: "Exempelannons.".into(), source: "platsbanken".into(), ..Default::default() }).collect();
    let run3 = store.start_run().unwrap();
    store.finish_run(run3, &[jobs.clone(), more].concat(), 0).unwrap();
    mark("demo-11", &[("intresserad", 12), ("sökt", 11), ("intervju", 4)]);
    mark("demo-12", &[("intresserad", 16), ("sökt", 15)]);
    mark("demo-13", &[("sökt", 9)]);
    mark("demo-14", &[("sökt", 3)]);
    mark("demo-15", &[("sökt", 17), ("avslag", 6)]);
    mark("demo-6", &[("intresserad", 2)]);
    mark("demo-3", &[("intresserad", 1)]);
    store.save_mail("demo-11", Some(&json!({"job_id": "demo-11", "found": true, "kind": "intervjuinbjudan", "date": (now - Duration::days(5)).format("%Y-%m-%d").to_string(), "sender": "Lena Ek, Rekrytering",
        "subject": "Intervju – Linuxingenjör", "summary": "Bolaget vill boka en intervju och föreslår två tider i början av januari.", "thread_id": "18c1a2b3c4d5e6f7", "suggested_stage": "intervju", "key": "18c1a2b3c4d5e6f7|demo"}))).unwrap();
    // a-kassa journal entries
    store.add_activity(&(now - Duration::days(6)).format("%Y-%m-%d").to_string(), "spontan", true, "Havsutsikt Hosting AB", "Systemtekniker", "E-post", "Skickade CV och brev").unwrap();
    store.add_activity(&(now - Duration::days(4)).format("%Y-%m-%d").to_string(), "intervju", false, "Vattenfallet Nät AB", "Videomöte", "Telefon", "").unwrap();
    store.add_activity(&(now - Duration::days(10)).format("%Y-%m-%d").to_string(), "massa", false, "Jobbmässa Malmö", "", "Personligt besök", "").unwrap();

    // settings for the demo person
    let mut cfg = config::load();
    cfg.sender_name = "Alex Berg".into();
    cfg.akassa_mode = true;
    cfg.akassa_min_jobs = 6;
    cfg.follow_up_days = 0;        // no reminder text in the sidebar of the screenshots
    config::save(&cfg).unwrap();
    let _ = profile::profile_path();
    println!("demo data written to {}", paths::data_dir().display());
}
