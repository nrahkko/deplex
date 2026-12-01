-- Toiveet (beta.19, päätös 31.10.2026): ylläpitäjä tarkastelee, hyväksyy ja hylkää toiveet Mediassa.
-- Seerr hoitaa edelleen Radarrin ja Sonarrin; tämä taulu muistaa, kuka toivoi mitä, jotta hylkäyksen
-- syy ja kirjastoon tulo voidaan kertoa toivojalle. Seerrin pyyntö on `seerr_request` (puuttuu, jos
-- sama elokuva tai sarja oli jo toivottu: silloin tila luetaan Seerrin mediatiedoista).
create table toive (
    id              uuid primary key default gen_random_uuid(),
    account_id      uuid not null references account(id) on delete cascade,
    profile_id      uuid references profile(id) on delete set null,
    profile_name    text not null,
    kind            text not null check (kind in ('movie', 'series')),
    tmdb_id         integer not null check (tmdb_id > 0),
    title           text not null,
    year            integer,
    poster          text,
    seerr_request   integer,
    seerr_user      integer not null,
    status          text not null default 'odottaa'
                    check (status in ('odottaa', 'hyvaksytty', 'hylatty', 'kirjastossa')),
    reason          text check (reason is null or char_length(reason) <= 500),
    item_id         text,
    created_at      timestamptz not null default now(),
    decided_at      timestamptz,
    decided_by      uuid references account(id) on delete set null,
    available_at    timestamptz,
    notice_seen_at  timestamptz
);

create index toive_tila on toive (status, created_at desc);
create index toive_profiili on toive (profile_id, created_at desc);
create index toive_media on toive (kind, tmdb_id);
