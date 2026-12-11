# Changelog

All notable changes to Mailroom are documented here.
Commits follow the [Gitmoji](https://gitmoji.dev/) convention.

## 26.12.11

### Features

- ✨ keep recent live events per topic so streams can resume
- ✨ serve the api, live events and the embedded web app behind the access guard
- ✨ add the web shell with live inbox counts, shortcuts and the command palette
- ✨ parse mail and the search language in crates/mail
- ✨ run smtp sessions with auth, pipelining and limits
- ✨ store mail in sqlite with one writer, fts5 search and retention
- ✨ ingest over smtp into inboxes and load config.toml
- ✨ generate capacity workloads
- ✨ read one message and change stored mail in the store
- ✨ serve message lists, detail, raw, parts, sandboxed html and bulk changes
- ✨ extract links and one-time codes at ingest
- ✨ wait for the next mail that matches a query, and assert on it
- ✨ read mail in the ui: live list, reader tabs, keys and inbox actions
- ✨ show links and codes in the reader, and copy the primary ones with c and l
- ✨ find codes in the subject, lowercase codes and french, spanish and italian codes
- ✨ show how to send mail to an empty inbox
- ✨ add the Mailroom logo, three variants, with variant A in the frame and favicon
- ✨ tag mail by inbox rules and by hand, and release it to a relay
- ✨ serve mcp at /mcp and add the mcp bridge, sendmail, wait, list, ingest and export
- ✨ add an smtp auth file, cram-md5, starttls, implicit tls and chaos to the session
- ✨ keep inbox settings and chaos triggers in the store
- ✨ serve smtp with an auth file and tls, and change inbox settings over the api
- ✨ edit tags with t, tag rules per inbox and a release dialog
- ✨ check html against caniemail and links when asked
- ✨ show html support and link results in the checks tab
- ✨ edit an inbox's retention, plus-address tags and chaos in the ui
- ✨ add the release_message mcp tool
- ✨ edit the tag rules in the inbox settings
- ✨ add a right-click menu to list rows and a read toggle to the reader

### Fixes

- 🐛 read the -0000 date zone as utc in three django fixture expectations
- 🐛 stop cleanly on sigterm, not only on ctrl-c
- 🐛 stop the code extractor from scanning long lines again and again
- 🐛 answer to mailroom-sendmail as well as sendmail
- 🐛 skip one-time links in the link check and keep the HTML score a hint
- 🐛 stop reading coder, copyright years and newsletter sign-ups as codes and sign-in links

### Performance

- ⚡ run searches from the fts index and pace its merges
- ⚡ cut the writer's statement round trips and grow the log
- ⚡️ keep trace headers out of the search index
- ⚡️ build sqlite without memory statistics so busy readers stop stalling the writer
- ⚡ use mimalloc on the musl builds

### Security

- 🔒️ block every release while the relay allowlist is empty
- 🔒️ end smtp sessions that speak http or keep guessing logins
- 🔒️ give up on a relay that stays silent after 30 seconds
- 🔒️ refuse a host with anything after its closing bracket
- 🔒️ refuse cross-site api calls, add --allow-host and a 16 character token minimum
- 🔒️ create the data dir with mode 0700 on unix
- 🔒️ warn about open smtp on a network bind and quiet rmcp logs by default

### Interface

- 💄 make sidebar rows 28px high
- 💄 ship logo c, the stack of mail, in the app and the readme
- 💄 show the empty inbox guide in the reader area on wide screens
- ♿ name the copy code control with hidden text
- ♿ darken the light destructive text token to pass contrast
- 💄 show no time and a short label for skipped links
- 💄 format dates and times with the system's region and hour cycle

### Other changes

- 📝 plan mailroom: briefing, contracts, decisions, milestones and the settled inbox design
- 🎨 keep the approved inbox prototype for milestones 03 and 04 to port
- 📌 pin mailpit v1.34.0 and caniemail with its license
- 📝 settle the search grammar, resources, wait and assert, events and mcp tools
- 📝 pin the checked crate versions in the stack
- 🧪 add the mime fixture corpus with expectations
- 📝 settle the extraction and parsing rules in the mail model
- ✅ close milestone 01 with its evidence and align the api contract with the corpus
- 🏗️ scaffold the workspace and the shared store, hub and wire types
- 📝 record milestone 03 evidence and the web checks
- 🔧 settle the store defaults and harden the kill test
- ♻️ vacuum in small steps while idle and time purges
- 📝 report milestone 02 with its measurements
- ✅ close wave 2: keep serving when stderr closes, record milestones 02 and 03
- 🗃️ store links and codes with their counts
- 🔥 remove the inbox prototype now that apps/web has its list and reader
- 🔨 seed demo mail over smtp into three inboxes
- 📝 report milestone 04 with screenshots and the contract rows it added
- 📝 dim only sender and subject on read rows to keep aa contrast
- 📝 record the paused wave 3 in the status
- 📝 record main at milestone 04 in the status
- 📝 record the decisions for finishing the product in the status
- 🗃️ delete extraction rows in purge, next to the other side tables
- 📝 show how tests wait for and assert on mail with curl, playwright, vitest and pest
- 📝 report milestone 05 with latency, code precision and recall and screenshots
- 📝 close wave 3: mark 04 complete and record main at milestone 05
- 🔧 let parallel checkouts shift the e2e ports
- 📝 record the running wave 4 in the status
- 📄 add the mit license, a first readme and the community files
- 🔨 cut calver releases with a gitmoji changelog and a vYY.M.D-sha tag
- 👷 run rust, web and e2e checks in ci and gate the binary size
- 👷 build, sign, smoke-test and publish five targets and the homebrew formula
- ♻️ build the envelope of mail without smtp in one place
- ➕ add rmcp 3.12 without chrono, schemars and a hyper client
- 📝 report milestone 06 with the mcp transcript
- 📝 report milestone 10 with the local builds, smoke tests and formula install
- 📝 report milestone 08 with release, allowlist and secret evidence and screenshots
- 📝 report milestone 09 with corpus scores, binary size and screenshots
- 📝 report milestone 07 with the long-line finding, client runs and screenshots
- 📝 give tag rules their own route in the api contract
- 📝 record wave 4 merged on its integration branch
- 📝 record the wave 4 rating page and the open merge
- 📝 settle sidebar rows, the empty inbox guide and the logo in design.md
- 📝 record wave 4 on main and the ratings
- 📝 mark milestones 06 to 10 complete
- ♻️ use one tls mode type for the smtp flag and the relay
- 📄 ship the caniemail notice in release archives
- 📝 document wait, sendmail mode and mcp setup in the testing guide
- 📝 record the wave 4 follow-ups and the running release gate
- 📝 record the follow-ups on main
- 📝 write the user guide: install, app setup, search, MCP and config
- ✅ fail when a cli flag or variable is missing from the config guide
- 📝 link the user guide and config reference from the readme
- ✅ test the access rules on every route, the secrets and mcp's outbound traffic
- ✅ show in a browser that a hostile mail loads nothing until images are asked for
- 📝 write the security section of the release gate report
- 📝 record the security pass and decisions in the status
- 📝 document the proxy setup, open smtp, data dir mode, logs and decision 0005 updates
- 📝 record Mike's answers to the six security decisions
- 📝 record the running gate measurements
- ✅ run the list and reader journeys in webkit and a firefox smoke run on purpose
- 🔨 add the release gate harness: companions, probes and the journeys
- 📝 report the release gate targets, journeys and browser runs
- 📝 relax sustained ingest to 750 msgs/s and state memory targets in mib
- 📝 record the gate results and decisions
- 📸 add dark screenshots and the demo gif
- 📝 show the screenshots and the demo gif in the readme
- 📌 pin mimalloc to the version whose option indexes main.rs uses
- 📝 mark milestone 11 complete
- 📝 state that the targets hold on the reference machine only
- 📝 record milestone 11 on main and the open release
- 📝 record the github remote in the status
- ⬆️ pin rust 1.100.1
- 📝 record the fixes going into the first release

