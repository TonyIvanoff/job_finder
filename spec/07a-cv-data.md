## 7a. CV data tables (for §7.2–7.3)

Data only; the rules are in §7. Authored for this project (D27, D29). All terms are matched with §6.1
(normalised: lowercase, no diacritics, from a word start; ≤3 chars = whole word), so Lithuanian stems are written
without diacritics and without endings (`vadov` hits vadovas/vadovė/vadovauti). Terms are listed lowercase.

### 7a.1 Skill taxonomy (15 groups)

The group name is the key stored in `profile.skill_groups`. "EN" and "LT" terms are one list in code; LT stems
cover Lithuanian CVs and job ads.

| Group | EN terms | LT stems |
|---|---|---|
| Project management | project management, project manager, pmp, prince2, ms project, project plan, roadmap, milestone, stakeholder, risk management, budget, scope, gantt, portfolio, programme, program management, pmo | projekt, projektu valdym, rizik, biudzet, terminai, suinteresuot |
| Agile/Scrum | agile, scrum, kanban, safe, sprint, scrum master, product owner, backlog, retrospective, lean, jira align | judr, sprint, iteracij |
| ITSM/Support | itil, itsm, service desk, help desk, helpdesk, incident, problem management, change management, sla, servicenow, jira service, topdesk, ticket, it support, first line, second line, l1, l2 | aptarnavimo centr, incident, uzklaus, palaikym, it pagalb |
| Delivery/Operations | service delivery, delivery management, operations, continuous improvement, kpi, process improvement, vendor management, outsourcing, transition, capacity planning, six sigma, okr | paslaugu teikim, operacij, proces, tiekej, nuolatin tobulin |
| Cloud/Infrastructure | azure, aws, gcp, cloud, infrastructure, vmware, kubernetes, docker, terraform, linux, windows server, active directory, network, datacenter, data center, backup, cisco, office 365, microsoft 365, intune | debes, infrastruktur, tinkl, server, duomenu centr |
| Software development | java, python, javascript, typescript, c#, .net, c++, golang, php, ruby, kotlin, swift, react, angular, vue, node.js, sql, git, ci/cd, devops, microservices, rest api, software development, programming | programav, programin irang, kodo |
| Data/Analytics | data analysis, analytics, power bi, tableau, looker, excel, sql, data warehouse, etl, reporting, bi, statistics, machine learning, data science, dashboards | duomenu anali, analiz, ataskait, statistik |
| Tools | jira, confluence, sharepoint, trello, asana, monday.com, miro, ms office, microsoft office, visio, notion, slack, teams, sap, salesforce, hubspot | |
| People management | team lead, people management, line management, coaching, mentoring, hiring, recruitment, performance review, leadership, team building, onboarding, managed a team, led a team | komand, vadovav, darbuotoj, ugdym, mentor, lyder |
| Finance/Banking | finance, banking, accounting, ifrs, audit, controlling, financial reporting, budgeting, forecasting, treasury, payments, fintech, compliance, aml, kyc, risk, credit | finans, bank, apskait, buhalter, audit, mokejim, atitikt, kredit |
| Sales/Customer | sales, account management, key account, business development, crm, customer success, customer service, client relationship, negotiation, b2b, b2c, pipeline, lead generation | pardavim, klient, derybos, verslo pletr, aptarnavim |
| Marketing | marketing, digital marketing, seo, sem, ppc, google ads, social media, content, brand, campaign, email marketing, google analytics, communication, pr | rinkodar, prekes zenkl, turin, kampanij, socialin tinkl, komunikacij |
| Logistics | logistics, supply chain, procurement, purchasing, warehouse, inventory, transport, shipping, freight, fleet, customs, wms, erp | logistik, tiekim, pirkim, sandel, atsarg, transport, krovin, muitin |
| Design/UX | ux, ui, user experience, user interface, figma, sketch, adobe xd, photoshop, illustrator, wireframe, prototype, usability, design system, graphic design | dizain, vartotojo patirt, maket, prototip |
| HR | human resources, hr, recruitment, talent acquisition, payroll, onboarding, employee relations, compensation, benefits, hris, labour law, people operations | personal, atrank, darbo uzmokest, idarbinim, darbo teis |

Software skills for the "developer" red-flag rule (§7.3: ≥4 software skills) = the Software development terms.

### 7a.2 Group → search query map

Used for "queries from the 3 strongest skill groups" (§7.2). Strongest = most matched terms.

| Group | Senior query | Non-senior query |
|---|---|---|
| Project management | project manager | project coordinator |
| Agile/Scrum | scrum master | scrum master |
| ITSM/Support | service desk manager | it support specialist |
| Delivery/Operations | service delivery manager | operations specialist |
| Cloud/Infrastructure | infrastructure manager | system administrator |
| Software development | engineering manager | software developer |
| Data/Analytics | data analytics manager | data analyst |
| Tools | — (no query) | — |
| People management | team lead | team lead |
| Finance/Banking | finance manager | financial analyst |
| Sales/Customer | account manager | sales representative |
| Marketing | marketing manager | marketing specialist |
| Logistics | logistics manager | logistics coordinator |
| Design/UX | design lead | ux designer |
| HR | hr manager | hr specialist |

### 7a.3 Languages (16)

"Stems" = what is searched in the CV and in job ads (EN name, LT name, native name). `Key` is stored.

| Key | Stems | Nordic | Common (no bonus) |
|---|---|---|---|
| english | english, anglu | | yes |
| lithuanian | lithuanian, lietuviu, lietuvisk | | yes |
| russian | russian, rusu, русск | | yes |
| norwegian | norwegian, norvegu, norsk | yes | |
| swedish | swedish, svedu, svensk | yes | |
| danish | danish, danu, dansk | yes | |
| finnish | finnish, suomiu | | |
| german | german, vokieciu, deutsch | | |
| french | french, prancuzu, francais | | |
| polish | polish, lenku, polski | | |
| spanish | spanish, ispanu, espanol | | |
| italian | italian, italu, italiano | | |
| dutch | dutch, olandu, nederlands | | |
| latvian | latvian, latviu, latviesu | | |
| estonian | estonian, estu | | |
| ukrainian | ukrainian, ukrainieciu, украинск | | |

- Stems are language forms (LT genitive plural `-u`), not country names, so "Riga, Latvia" or "Prancūzija" does
  not count as a language.
- Nordic set (mutually understood, §7.3): norwegian, swedish, danish. Finnish is not in it.
- Language bonus (§7.3) = stems of the user's non-common languages; if any Nordic language: + `scandinav`, `nordic`.
- Penalty pool (§7.3, = default `profile.language_penalty` plus these 16): german, vokiec, french, prancuz,
  italian, spanish, dutch, finnish, suomi, latvian, estonian, japanese, chinese, turkish, czech, hungarian,
  norwegian, swedish, danish, polish, ukrainian. The user's languages are removed; knowing any Nordic language
  removes all three Nordic ones.
- Basic-level markers (within 30 chars after the language): limited, basic, elementary, beginner, a1, a2,
  pradin, bazin, pagrindin, silpn.

### 7a.4 Cities (11)

| City | Stems (EN + LT cases) |
|---|---|
| Vilnius | vilni |
| Kaunas | kaun |
| Klaipėda | klaiped |
| Šiauliai | siaul |
| Panevėžys | panevez |
| Alytus | alyt |
| Marijampolė | marijampol |
| Utena | uten |
| Riga | riga, ryg |
| Tallinn | tallin, talin |
| Warsaw | warsaw, varsuv, warszaw |

The CV city is the first city found in the CV's first 15 lines, else the most frequent one. Its stems go into
`locations` together with the defaults.

### 7a.5 Role nouns and title words

- EN role nouns: manager, lead, leader, head, director, engineer, developer, analyst, consultant, specialist,
  coordinator, administrator, officer, architect, designer, accountant, agent, owner, scientist, tester,
  assistant, representative, advisor, adviser, executive, supervisor, programmer, recruiter, controller, auditor.
- LT role nouns (normalised stems): vadov, specialist, vadybinink, inzinier, programuotoj, analitik, konsultant,
  direktor, koordinator, administrator, buhalter, architekt, dizainer, testuotoj, asistent, atstov, patarej,
  auditor, kontrolier.
- Lead title words (senior, §7.2): manager, lead, leader, head, director, chief, officer, vadov, direktor, owner,
  supervisor.
- C-level abbreviations recognised as titles: ceo, coo, cto, cio, cfo, cmo, cpo, ciso.
- Words skipped when reducing a title to its last 2 meaningful words: senior, sr, junior, jr, team, group,
  department, dept, global, regional, international, principal, associate, deputy, acting, interim, vyresn,
  jaunesn, of, and, the, for, in, at, ir, &, -, /. A title "Head of X" reduces to "head of X".
- Generic title words not used as `it_words` (§7.3): the role nouns above, the skipped words, plus: it (added
  once on its own), business, general, chief, officer, specialist, office.

### 7a.6 C-level map

| Title / abbreviation | Query |
|---|---|
| Chief Executive Officer, CEO, Managing Director, generalinis direktor | general manager |
| Chief Operating Officer, COO | operations manager |
| Chief Technology Officer, Chief Information Officer, CTO, CIO, CISO | head of it |
| Chief Financial Officer, CFO | finance manager |
| Chief Marketing Officer, CMO | marketing manager |
| Chief Product Officer, CPO | head of product |

### 7a.7 Lithuanian → English role map (D34)

A Lithuanian title query gets an English twin by mapping its words in order (unmapped words are dropped; if no
role noun maps, no twin). Matching is on normalised stems.

| LT stem | EN |
|---|---|
| vadov | manager |
| vadybinink | manager |
| direktor | director |
| specialist | specialist |
| inzinier | engineer |
| programuotoj | developer |
| analitik | analyst |
| konsultant | consultant |
| koordinator | coordinator |
| administrator | administrator |
| buhalter | accountant |
| architekt | architect |
| dizainer | designer |
| testuotoj | tester |
| asistent | assistant |
| atstov | representative |
| patarej | advisor |
| auditor | auditor |
| kontrolier | controller |
| projekt | project |
| pardavim | sales |
| rinkodar | marketing |
| finans | finance |
| personal | hr |
| logistik | logistics |
| klientu aptarnavim | customer service |
| produkt | product |
| paslaug | service |
| operacij | operations |
| kokyb | quality |
| duomen | data |
| verslo | business |
| pletr | development |
| it | it |
| komand | team |
| skyriaus | department |
| vyresn | senior |
| jaunesn | junior |

Examples: "projektų vadovas" → "project manager"; "IT projektų vadovė" → "it project manager";
"pardavimų vadybininkas" → "sales manager"; "duomenų analitikas" → "data analyst".
