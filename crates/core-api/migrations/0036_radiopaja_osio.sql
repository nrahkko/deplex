-- Radiopaja-osio (1.9, päätös 6.12.2026: P-RADIO6–9 = A, A, A, A): live-radio, podcastit ja niiden lisäys.
-- radiopalvelin: palvelimet (verkkonimet), joilta kanavia ja podcasteja saa lisätä ilman uutta hyväksyntää.
-- radiolahde: aikuisen profiilin lisäyspyyntö (kanava tai podcast). Tunnetulta palvelimelta pyyntö menee Radiopajaan
-- heti (lisatty); uudelta palvelimelta se odottaa ylläpitäjän hyväksyntää (odottaa → lisatty / hylatty / virhe).
-- podcast_kohta: profiilin kuuntelukohta jaksoittain (jatka siitä mihin jäit).
create table if not exists radiopalvelin (
    host         text primary key check (char_length(host) between 1 and 253),
    approved_at  timestamptz not null default now(),
    approved_by  uuid references account(id) on delete set null
);

create table if not exists radiolahde (
    id            uuid primary key default gen_random_uuid(),
    kind          text not null check (kind in ('kanava', 'podcast')),
    name          text not null default '' check (char_length(name) <= 120),
    url           text not null check (char_length(url) between 8 and 2000),
    host          text not null,
    account_id    uuid not null references account(id) on delete cascade,
    profile_id    uuid references profile(id) on delete set null,
    profile_name  text not null,
    status        text not null default 'odottaa' check (status in ('odottaa', 'lisatty', 'hylatty', 'virhe')),
    reason        text check (reason is null or char_length(reason) <= 500),
    radio_id      integer,
    created_at    timestamptz not null default now(),
    decided_at    timestamptz,
    decided_by    uuid references account(id) on delete set null
);
create index if not exists radiolahde_tila on radiolahde (status, created_at desc);
create index if not exists radiolahde_profiili on radiolahde (profile_id, created_at desc);

create table if not exists podcast_kohta (
    profile_id  uuid not null references profile(id) on delete cascade,
    episode_id  integer not null,
    position    real not null default 0 check (position >= 0),
    duration    real not null default 0 check (duration >= 0),
    played      boolean not null default false,
    updated_at  timestamptz not null default now(),
    primary key (profile_id, episode_id)
);
