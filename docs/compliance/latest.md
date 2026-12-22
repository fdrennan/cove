# Licence compliance - 2026-12-22T23:21:31Z

Cove commit `90ea571d`. 5 pass, 0 fail, 2 skipped. Written by `onprem/compliance.py`; the duties are explained in `docs/ideas-and-licences.md`. Engineering evidence, not a legal opinion.

| | Check | Tool | Duty | Evidence |
|---|---|---|---|---|
| PASS | `cove.licence` (gate) | Cove | Cove is MIT, and says so where people see it | LICENSE starts 'MIT License'; About states MIT: yes |
| skip | `cove.dependency-licences` (gate) | Cove | Every crate linked into Cove is usable under a permissive licence (nothing copyleft reaches Cove's code) | no cargo metadata given (--metadata) |
| skip | `cove.notices-current` (gate) | Cove | THIRD-PARTY-NOTICES.txt matches the Cargo.lock being built | no cargo metadata given (--metadata) |
| PASS | `cove.notices-packaged` (gate) | Cove | Every package Cove ships carries LICENSE and the notices | deb, dmg, linux and windows builds copy LICENSE + THIRD-PARTY-NOTICES.txt |
| PASS | `cove.not-derivative` (gate) | Cove | No line of RStudio's, Inlet's, quarto-dev/quarto's or Positron's code, text or CSS is in Cove (read for behaviour only) | 104666 Cove lines (>= 20 chars) against 795021 distinct RStudio + Inlet + restricted Quarto/Positron lines; 94 allow-listed generic lines; no other match |
| PASS | `platform.no-marks-in-hostnames` (gate) | Cove + Inlet | No Posit mark (RStudio, Posit, Positron, Shiny) in any served ndexr hostname | 548 vhosts, none names a Posit mark |
| PASS | `positron.not-hosted` (gate) | Positron | Positron (Elastic License 2.0) is not offered to others: no enabled vhost routes its sessions | no enabled vhost includes positron_sessions.conf |
