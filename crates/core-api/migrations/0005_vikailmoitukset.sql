-- Vikailmoitukset (beta.12, päätös 26.10.2026).
--
-- Käyttäjä ilmoittaa viasta tai korjausta vaativasta asiasta napilla (käyttäjävalikko,
-- elokuvasoitin, suora TV). Ilmoitus ja selaimen keräämät tekniset tiedot tallennetaan
-- tänne; ylläpitäjä näkee ne asetuksista, ja korjaaja (Claude) lukee ne tietokannasta.
--
-- Muutos on lisäävä. Peruutus (paluu beta.11:een): deploy/0005_vikailmoitukset_peruutus.sql.

create table bug_report (
    id           uuid primary key default gen_random_uuid(),
    created_at   timestamptz not null default now(),
    account_id   uuid references account(id) on delete set null,
    profile_id   uuid references profile(id) on delete set null,
    -- Nimet talteen ilmoitushetkellä: tili tai profiili voi myöhemmin poistua.
    account_name text not null,
    profile_name text,
    -- selain = verkkosivu, laite = televisiosovellus (beta.10:n laiteistunto).
    client_kind  text not null check (client_kind in ('selain', 'laite')),
    message      text not null check (char_length(message) between 1 and 2000),
    -- Sivun polku ilman kyselyä (esim. /katso/<id>) ja kohteen tunniste soittimesta.
    page         text check (char_length(page) <= 300),
    item_id      text check (char_length(item_id) <= 100),
    app_version  text not null,
    user_agent   text,
    -- Selaimen keräämät tekniset tiedot (soittimen tila, viimeisimmät virheet), enintään 16 kt.
    context      jsonb not null default '{}',
    status       text not null default 'uusi'
                 check (status in ('uusi', 'tutkitaan', 'korjattu', 'ei_korjata')),
    note         text check (char_length(note) <= 2000),
    handled_at   timestamptz,
    handled_by   uuid references account(id) on delete set null
);

create index bug_report_aika on bug_report (created_at desc);
create index bug_report_tili on bug_report (account_id, created_at desc);
