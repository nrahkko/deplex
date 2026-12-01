-- Tilastot (beta.22, päätös 31.10.2026, ehdotus ee985ead, päätös B): ytimen katseluloki.
-- Jellyfin näkee kaikki toistot ytimen nimissä, joten laite ja paikka kirjataan täällä.
-- Säilytys: IP-osoite vain lyhennettynä (198.51.x.x) ja 90 vrk, tapahtumat 12 kk,
-- sen jälkeen vain kuukausikoosteet (katselu_kuukausi). Ei paikannusta (GeoIP).
create table katselu (
    id            uuid primary key default gen_random_uuid(),
    account_id    uuid not null references account(id) on delete cascade,
    -- Profiilin poisto poistaa myös sen katseluhistorian (kuten Asetusten vahvistus kertoo).
    profile_id    uuid references profile(id) on delete cascade,
    profile_name  text not null,
    -- Selaimen tai television istunto, cast-istunto. Ei viiteavainta: istunnot poistuvat.
    session_id    uuid not null,
    item_id       text not null,
    laji          text not null check (laji in ('elokuva', 'jakso', 'suora', 'musiikki', 'muu')),
    title         text not null,
    series_id     text,
    series_name   text,
    season        integer,
    episode       integer,
    laite_laji    text not null check (laite_laji in ('selain', 'tv', 'cast')),
    laite         text not null,
    koti          boolean not null,
    ip            text,
    started_at    timestamptz not null default now(),
    last_at       timestamptz not null default now(),
    ended_at      timestamptz,
    -- Katseluaika sekunteina (raporttien välit, kun toisto ei ollut tauolla).
    katsottu_s    integer not null default 0 check (katsottu_s >= 0),
    tauko         boolean not null default false,
    kohta_s       integer
);

create index katselu_aika on katselu (started_at desc);
create index katselu_avoin on katselu (session_id, item_id) where ended_at is null;

-- Yli 12 kk vanhat tapahtumat tiivistetään tänne (kuukausi, profiili, kohde, laite).
create table katselu_kuukausi (
    kuukausi      date not null,
    account_id    uuid references account(id) on delete cascade,
    profile_id    uuid references profile(id) on delete cascade,
    profile_name  text not null,
    laji          text not null,
    item_id       text not null,
    title         text not null,
    series_id     text,
    series_name   text,
    laite_laji    text not null,
    laite         text not null,
    tapahtumat    integer not null,
    kotona        integer not null,
    kerrat        integer not null,
    sekunnit      bigint not null
);

create index katselu_kuukausi_kk on katselu_kuukausi (kuukausi);
