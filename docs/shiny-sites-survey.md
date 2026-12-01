# Shiny module sites on domain hosts: survey

Measured 2026-12-01 by `scripts/shiny-host/survey.py` (step 6 of
`replace-ndexr-repo.md`). Every `module.r` site in `src/domains` (owner-nested
and flat; the two `APP_KIND=port` sites with a stray `module.r`, cv.ndexr.io
and ndexr.ndexr.io, left out) was grouped by owner and domain, one
`scripts/shiny-host/host.R` started per group on a spare loopback port
(`nice 10`, two groups at a time, no warmup), and `GET /` sent for each host
with its Host header, 60 s each. Box load average was 62-71 throughout.

## Counts

- **139 sites** in **13 domain hosts** (owner/domain).
- **136 answered 200** with their page on the first pass; **3 did not**, and all
  3 answered 200 on a second run with a longer wait (below).
- **0 module load failures**, 0 "Unknown site" pages, 0 crashed hosts.

| Domain host | Sites |
|---|---|
| drennanfreddy/ndexr.io | 113 |
| _flat/ndexr.io | 8 |
| 111011475571bsr1/ndexr.io | 5 |
| drennanfreddy/sankalpa.health | 2 |
| nkayd1959/ndexr.io | 2 |
| andreistoian/ndexr.io | 2 |
| nkd1959/nancydrennan.com | 1 |
| nataliemancini/ndexr.io | 1 |
| adam/ndexr.io | 1 |
| drennanfreddy/fdrennan.com | 1 |
| fdrennan/ndexr.io | 1 |
| mleannmusic/ndexr.io | 1 |
| folafagbo/ndexr.io | 1 |

## First-pass failures, by cause

**Slower than the 60 s survey limit (2).** Both answered on the retry; the
router is slow on them too.

- `svbt.ndexr.io`: 200 in 98.6 s on a cold host (its first load walks the
  svbt build tree). The console pays this at boot, when it warms every
  domain; a domain host does the same with `SHINY_HOST_WARM` left on (the
  default; the survey turned it off). Through the router today: 302 (a gate).
- `tree.ndexr.io`: 200, 657 KB in 47 s on retry; 41.8 s through the router.

**Connection refused once (1).** `test.adam.ndexr.io`: its host logged
"Listening" and then refused the request; a second start answered 200 in
6.3 s. Not reproduced. Through the router today: 503.

## Warnings seen (pages still 200)

- `src/app.r` `.domain_dep_dirs` runs `gregexpr` over every `.r` file in a
  domain; latin-1 files (vendored R sources with `µ`, non-breaking spaces)
  give "input string N is invalid" and once "stack imbalance in 'lapply'".
  Same code as the console, so the same warnings there.
- `dmg.ndexr.io`: `unable to load module "../svbt.ndexr.io/lanes"` (a
  relative import that only resolves from the flat layout).

## All sites

| Host | Owner | Domain | Status | Bytes | Title | Error |
|---|---|---|---|---|---|---|
| colors.ndexr.io | 111011475571bsr1 | ndexr.io | 200 | 13957 | Color registry |  |
| lenses.ndexr.io | 111011475571bsr1 | ndexr.io | 200 | 14019 | Lenses registry |  |
| ood.ndexr.io | 111011475571bsr1 | ndexr.io | 200 | 14140 | Ndexr registry |  |
| policy.ndexr.io | 111011475571bsr1 | ndexr.io | 200 | 14117 | Policy registry |  |
| thedatashrink.ndexr.io | 111011475571bsr1 | ndexr.io | 200 | 14654 | TheDataShrink Power BI diagnostics |  |
| backpacking.ndexr.io | _flat | ndexr.io | 200 | 13396 | Backpacking |  |
| connect.ndexr.io | _flat | ndexr.io | 200 | 14497 | ndexr Posit Platform Launcher |  |
| console.ndexr.io | _flat | ndexr.io | 200 | 11296 | ndexr console |  |
| fleet.ndexr.io | _flat | ndexr.io | 200 | 13663 | fleet · ndexr - orchestration |  |
| hpc.ndexr.io | _flat | ndexr.io | 200 | 41345 | ndexr HPC Cluster Control |  |
| images.ndexr.io | _flat | ndexr.io | 200 | 20159 | images · ndexr |  |
| nginx.ndexr.io | _flat | ndexr.io | 200 | 14328 | One name per application |  |
| runner.ndexr.io | _flat | ndexr.io | 200 | 16105 | Runner: GitLab CI build monitor |  |
| test.adam.ndexr.io | adam | ndexr.io | 0 (retry: 200, 14,354 B in 6.3 s) | 46 |  | timeout/no answer: <urlopen error [Errno 111] Connection refused> |
| spc.ndexr.io | andreistoian | ndexr.io | 200 | 14035 | SPC registry |  |
| spectrumefficiencylimited.ndexr.io | andreistoian | ndexr.io | 200 | 37411 | Spectrum Efficiency Limited registry |  |
| fdrennan.com | drennanfreddy | fdrennan.com | 200 | 14202 | Freddy Drennan — Portfolio & Projects |  |
| admin.ndexr.io | drennanfreddy | ndexr.io | 200 | 55128 | Admin: users, roles, audit logs |  |
| agents.ndexr.io | drennanfreddy | ndexr.io | 200 | 14396 | Ndexr Agents Console |  |
| api.ndexr.io | drennanfreddy | ndexr.io | 200 | 14361 | ndexr API keys: mint, inspect, revoke |  |
| apps.ndexr.io | drennanfreddy | ndexr.io | 200 | 14493 | ndexr Shiny app and config launcher |  |
| aws.ndexr.io | drennanfreddy | ndexr.io | 200 | 14383 | AWS infrastructure dashboard |  |
| backpacking.ndexr.io | drennanfreddy | ndexr.io | 200 | 13396 | Backpacking |  |
| billing.ndexr.io | drennanfreddy | ndexr.io | 200 | 14533 | ndexr Billing: Plans and Invoices |  |
| biomarker.ndexr.io | drennanfreddy | ndexr.io | 200 | 191603 | biomarker360 |  |
| birds.ndexr.io | drennanfreddy | ndexr.io | 200 | 14552 | Colorado Front Range bird forecast |  |
| bisfrance.ndexr.io | drennanfreddy | ndexr.io | 200 | 14433 | bisfrance.ndexr.io |  |
| biz.ndexr.io | drennanfreddy | ndexr.io | 200 | 13652 | Weekly business health review |  |
| blog.ndexr.io | drennanfreddy | ndexr.io | 200 | 14495 | Field notes on R, data and systems |  |
| brand.ndexr.io | drennanfreddy | ndexr.io | 200 | 14368 | Ndexr Brand Kit: logos, colours, fonts |  |
| budget.ndexr.io | drennanfreddy | ndexr.io | 200 | 13809 | Household budget and bill report |  |
| build.ndexr.io | drennanfreddy | ndexr.io | 200 | 59569 | Live builds: status, timeline, registry |  |
| cdisc.ndexr.io | drennanfreddy | ndexr.io | 200 | 14534 | CDISC replication: an open reply |  |
| cli.ndexr.io | drennanfreddy | ndexr.io | 200 | 36027 | ndexr Rust CLI inspector |  |
| commons.ndexr.io | drennanfreddy | ndexr.io | 200 | 13460 | ndexr Commons registry |  |
| complaints.ndexr.io | drennanfreddy | ndexr.io | 200 | 21220 | Complaints registry |  |
| console.ndexr.io | drennanfreddy | ndexr.io | 200 | 11299 | ndexr console |  |
| consult.ndexr.io | drennanfreddy | ndexr.io | 200 | 14476 | ndexr consulting: client websites |  |
| costs.ndexr.io | drennanfreddy | ndexr.io | 200 | 14534 | ndexr costs |  |
| cp.ndexr.io | drennanfreddy | ndexr.io | 200 | 14695 | Bespoke property management in Cornwall |  |
| cvmfs.ndexr.io | drennanfreddy | ndexr.io | 200 | 14655 | CVMFS ndexr software stack guide |  |
| databricks.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14620 | Regeneron Databricks registry |  |
| diff.ndexr.io | drennanfreddy | ndexr.io | 200 | 14250 | Visual text and R package diff |  |
| dmg.ndexr.io | drennanfreddy | ndexr.io | 200 | 14144 | DMG registry |  |
| dns.ndexr.io | drennanfreddy | ndexr.io | 200 | 14388 | DNS Explorer: lookup, trace, subdomains |  |
| eb.ndexr.io | drennanfreddy | ndexr.io | 200 | 14417 | EasyBuild Trees: .eb dependency registry |  |
| ed.ndexr.io | drennanfreddy | ndexr.io | 200 | 14465 | Summary of If Anyone Builds It |  |
| elnino.ndexr.io | drennanfreddy | ndexr.io | 200 | 58361 | El Niño data registry |  |
| exec.ndexr.io | drennanfreddy | ndexr.io | 200 | 12882 | Exec: AI executive assistant |  |
| fad.ndexr.io | drennanfreddy | ndexr.io | 200 | 14474 | Foundations of Application Development |  |
| fam.ndexr.io | drennanfreddy | ndexr.io | 200 | 14554 | Family health insurance lookup |  |
| fda.ndexr.io | drennanfreddy | ndexr.io | 200 | 14575 | ndexr proposal for FDA submissions |  |
| fleet.ndexr.io | drennanfreddy | ndexr.io | 200 | 13666 | fleet · ndexr - orchestration |  |
| fossi.ndexr.io | drennanfreddy | ndexr.io | 200 | 13596 | Foundations of Scientific Software |  |
| games.ndexr.io | drennanfreddy | ndexr.io | 200 | 14189 | Ndexr games registry |  |
| gen.ndexr.io | drennanfreddy | ndexr.io | 200 | 14456 | Roche Demo: Cheminformatics & Data Viz |  |
| geo.ndexr.io | drennanfreddy | ndexr.io | 200 | 14467 | Geospatial Explorer: NZ/AU Field Data |  |
| git.ndexr.io | drennanfreddy | ndexr.io | 200 | 14651 | Git status board for ndexr repos |  |
| heatmap.ndexr.io | drennanfreddy | ndexr.io | 200 | 14142 | Heatmap: user activity analytics |  |
| images.ndexr.io | drennanfreddy | ndexr.io | 200 | 20127 | images · ndexr |  |
| iq.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14409 | Regeneron IQ registry |  |
| jira.ndexr.io | drennanfreddy | ndexr.io | 200 | 20594 | ndexr Issue and Sprint Board |  |
| kalshi.ndexr.io | drennanfreddy | ndexr.io | 200 | 14486 | Kalshi BTC 15m tracker & explorer |  |
| kernel.ndexr.io | drennanfreddy | ndexr.io | 200 | 14252 | Kernel registry (kernel.ndexr.io) |  |
| koodle.ndexr.io | drennanfreddy | ndexr.io | 200 | 14582 | Koodle Preschool Learning Platform |  |
| labs.ndexr.io | drennanfreddy | ndexr.io | 200 | 14509 | Curated Posit Team product notes |  |
| linear-programming.ndexr.io | drennanfreddy | ndexr.io | 200 | 14848 | Linear & integer programming, plainly |  |
| linkedin.ndexr.io | drennanfreddy | ndexr.io | 200 | 87367 | LinkedIn registry by ndexr |  |
| litmus.ndexr.io | drennanfreddy | ndexr.io | 200 | 14606 | Litmus: function-level R validation |  |
| logs.ndexr.io | drennanfreddy | ndexr.io | 200 | 13744 | Logs: live container and service log vie |  |
| manifest.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14508 | R and Python package manifest |  |
| mc.ndexr.io | drennanfreddy | ndexr.io | 200 | 14374 | ndexr Minecraft Server Hub |  |
| mep.ndexr.io | drennanfreddy | ndexr.io | 200 | 14483 | MEP engineering reference & tracking |  |
| my.ndexr.io | drennanfreddy | ndexr.io | 200 | 14324 | My Sites: domains and sites dashboard |  |
| nancy.ndexr.io | drennanfreddy | ndexr.io | 200 | 14214 | Nancy: personal site and dashboard |  |
| needs-pc.ndexr.io | drennanfreddy | ndexr.io | 200 | 59932 | Registry of things that need a PC |  |
| nginx.ndexr.io | drennanfreddy | ndexr.io | 200 | 14331 | One name per application |  |
| nrps.ndexr.io | drennanfreddy | ndexr.io | 200 | 14079 | NRPS registry |  |
| opensource.ndexr.io | drennanfreddy | ndexr.io | 200 | 14141 | Ndexr Open Source Registry |  |
| ot.ndexr.io | drennanfreddy | ndexr.io | 200 | 24344 | ndexr traces and metrics dashboard |  |
| paper.ndexr.io | drennanfreddy | ndexr.io | 200 | 14547 | ndexr Paper: build the ndexr ecosystem |  |
| pdfannotator.ndexr.io | drennanfreddy | ndexr.io | 200 | 17653 | Stylus annotator for PDFs and text |  |
| perf.ndexr.io | drennanfreddy | ndexr.io | 200 | 13884 | Site performance: timings and capacity |  |
| pg.ndexr.io | drennanfreddy | ndexr.io | 200 | 19787 | Postgres database explorer |  |
| pkg.ndexr.io | drennanfreddy | ndexr.io | 200 | 13810 | ndexr R package registry |  |
| poudre.ndexr.io | drennanfreddy | ndexr.io | 200 | 14545 | Cache la Poudre River flows & fishing |  |
| ppm.connect.ndexr.io | drennanfreddy | ndexr.io | 200 | 14251 | Registry |  |
| ppm.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14425 | Regeneron package registry |  |
| prefix.ndexr.io | drennanfreddy | ndexr.io | 200 | 14578 | Gentoo Prefix Manager |  |
| profit.ndexr.io | drennanfreddy | ndexr.io | 200 | 14391 | Revenue and growth dashboard |  |
| quotes.ndexr.io | drennanfreddy | ndexr.io | 200 | 14495 | Science Facts and Quotes |  |
| r.ndexr.io | drennanfreddy | ndexr.io | 200 | 25426 | rxedn R package explainer |  |
| reach.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14520 | Regeneron REACH registry |  |
| recipes.ndexr.io | drennanfreddy | ndexr.io | 200 | 36791 | Recipe index with shopping list |  |
| reddit.ndexr.io | drennanfreddy | ndexr.io | 200 | 14278 | ndexr community feed |  |
| reds.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14217 | Regeneron registry |  |
| referrals.ndexr.io | drennanfreddy | ndexr.io | 200 | 14481 | Referral Development Environment |  |
| regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14614 | Regeneron suite: overview and goals |  |
| repo.ndexr.io | drennanfreddy | ndexr.io | 200 | 14671 | R package mirror and build proposals |  |
| riemann.ndexr.io | drennanfreddy | ndexr.io | 200 | 179999 | Riemann registry |  |
| rocks.ndexr.io | drennanfreddy | ndexr.io | 200 | 14491 | Deep-time geology field guide |  |
| route.ndexr.io | drennanfreddy | ndexr.io | 200 | 13899 | ndexr Subdomain Routing |  |
| rpno.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14705 | RPNO: Regeneron attack-surface monitor |  |
| rpvm.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14365 | Regeneron RPVM registry |  |
| rrps.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14424 | Regeneron RRPS registry |  |
| rust.riemann.ndexr.io | drennanfreddy | ndexr.io | 200 | 14149 | Rust package registry |  |
| school.ndexr.io | drennanfreddy | ndexr.io | 200 | 14609 | Printable Words and Letters worksheets |  |
| scratch.ndexr.io | drennanfreddy | ndexr.io | 200 | 14114 | ndexr Scratch Registry |  |
| sites.ndexr.io | drennanfreddy | ndexr.io | 200 | 17767 | Directory of active ndexr sites |  |
| skills.ndexr.io | drennanfreddy | ndexr.io | 200 | 14384 | ndexr skill catalog and composer |  |
| slinky.ndexr.io | drennanfreddy | ndexr.io | 200 | 14194 | Slinky registry |  |
| social.ndexr.io | drennanfreddy | ndexr.io | 200 | 16024 | Ranked websites and reply threads |  |
| sssi.ndexr.io | drennanfreddy | ndexr.io | 200 | 178525 | Build once. Deliver everywhere. |  |
| stack.ndexr.io | drennanfreddy | ndexr.io | 200 | 14499 | EasyBuild software stack installer |  |
| stats.ndexr.io | drennanfreddy | ndexr.io | 200 | 14568 | ndexr fleet stats: commits and traffic |  |
| sushi.ndexr.io | drennanfreddy | ndexr.io | 200 | 14404 | Sushi registry (sushi.ndexr.io) |  |
| svbt.ndexr.io | drennanfreddy | ndexr.io | 0 (retry: 200, 14,657 B in 98.6 s) | 9 |  | timeout/no answer: timed out |
| taxes.ndexr.io | drennanfreddy | ndexr.io | 200 | 14239 | Tax Registry |  |
| tester.ndexr.io | drennanfreddy | ndexr.io | 200 | 14340 | Tester: login-gated module.r test site |  |
| tickets.regeneron.ndexr.io | drennanfreddy | ndexr.io | 200 | 14418 | Regeneron Tickets Registry |  |
| treasure.ndexr.io | drennanfreddy | ndexr.io | 200 | 14311 | Treasure hunt and geocaching tracker |  |
| tree.ndexr.io | drennanfreddy | ndexr.io | 0 (retry: 200, 656,680 B in 47.0 s) | 9 |  | timeout/no answer: timed out |
| valgenesis.ndexr.io | drennanfreddy | ndexr.io | 200 | 14357 | Valgenesis registry |  |
| watchtowr.ndexr.io | drennanfreddy | ndexr.io | 200 | 42198 | watchtowr registry |  |
| what.ndexr.io | drennanfreddy | ndexr.io | 200 | 14194 | ndexr registry: what it lists |  |
| whatamilookingat.ndexr.io | drennanfreddy | ndexr.io | 200 | 27853 | Identify the Boston building you face |  |
| why.ndexr.io | drennanfreddy | ndexr.io | 200 | 14377 | Why ndexr? The problems it solves |  |
| work.ndexr.io | drennanfreddy | ndexr.io | 200 | 13982 | ndexr work registry |  |
| workbench.connect.ndexr.io | drennanfreddy | ndexr.io | 200 | 14459 | Ndexr Connect Workbench Registry |  |
| xyzpharma.ndexr.io | drennanfreddy | ndexr.io | 200 | 41454 | XYZ Pharma Registry |  |
| sankalpa.health | drennanfreddy | sankalpa.health | 200 | 70589 | Nutritional therapy & yoga in Cornwall |  |
| yoga.sankalpa.health | drennanfreddy | sankalpa.health | 200 | 31185 | Sankalpa Yoga: classes and timetable |  |
| account.ndexr.io | fdrennan | ndexr.io | 200 | 14651 | ndexr Account: profile, passwords, API k |  |
| juliublue.ndexr.io | folafagbo | ndexr.io | 200 | 14294 | juliublue registry |  |
| minerals.ndexr.io | mleannmusic | ndexr.io | 200 | 14529 | Mineral Identification Database |  |
| nataliemancini.ndexr.io | nataliemancini | ndexr.io | 200 | 19846 | Nataliemancini registry |  |
| gardening.ndexr.io | nkayd1959 | ndexr.io | 200 | 14698 | Yard photo map, Fort Collins garden |  |
| kids-videos.ndexr.io | nkayd1959 | ndexr.io | 200 | 14493 | Kids music video maker |  |
| nancydrennan.com | nkd1959 | nancydrennan.com | 200 | 14313 | Nancy Drennan's personal site |  |
