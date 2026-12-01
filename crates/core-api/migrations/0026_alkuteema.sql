-- beta.48 (päätös 7.11.2026, suunnitelma osa 4; P-SKRIPTI A, P-TOISTO A): oma alkuteema.
-- Videot (ylläpitäjän lataamat MP4:t kansiossa DEPLEX_ALKUTEEMAT) ja tiedotekortit (teksti, voimassaoloaika).
-- Kohde: kaikki / aikuiset / lapset (lapsi = profiilin kind 'child'). Ylläpitäjän oletukset taulussa kv
-- (avain 'alkuteema_oletus'), joten niille ei tarvita omaa taulua.
create table alkuteema (
    id          uuid primary key,
    laji        text not null check (laji in ('video', 'kortti')),
    nimi        text not null,
    kohde       text not null default 'kaikki' check (kohde in ('kaikki', 'aikuiset', 'lapset')),
    aktiivinen  boolean not null default true,
    -- video
    koko        bigint,
    kesto_ms    integer,
    leveys      integer,
    korkeus     integer,
    aani        boolean,
    -- kortti
    teksti      text,
    alkaa       timestamptz,
    paattyy     timestamptz,
    kesto_s     integer check (kesto_s is null or kesto_s between 3 and 15),
    luoja       uuid references profile(id) on delete set null,
    luotu       timestamptz not null default now(),
    muokattu    timestamptz not null default now()
);
create index alkuteema_laji on alkuteema (laji, aktiivinen);

-- Profiilin valinta: 'oletus' (ylläpitäjän oletus), 'pois', 'valmis' (Media-tunnus), 'satunnainen', 'video:<uuid>'.
-- Arvo tarkistetaan ytimessä (ei check-rajoitetta, jotta uudet arvot eivät vaadi migraatiota).
alter table profile_player add column alkuteema text not null default 'oletus';
alter table profile_player add column tiedotteet boolean not null default true;
