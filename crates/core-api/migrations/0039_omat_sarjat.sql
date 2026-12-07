-- 1.12.0 (päätös 7.12.2026, A): sarjatallennus omille ja jaetuille kanaville sekä sarjojen tunnistus.
--
-- Omien kanavien oppaissa (iptv-org) ei yleensä ole sarjatietoa, joten Jellyfinin sarja-ajastus ei toimi.
-- Ydin pitää omaa sääntöä: kanava + ohjelman nimi. Jokainen tuleva samanniminen ohjelma ajastetaan
-- Jellyfiniin yksittäisenä tallennuksena, kun opas päivittyy. Sääntö kuuluu sen luoneelle tilille.
create table oma_sarjasaanto (
    id            uuid primary key default gen_random_uuid(),
    kanava_id     uuid not null references oma_kanava(id) on delete cascade,
    account_id    uuid not null references account(id) on delete cascade,
    otsikko       text not null check (length(otsikko) between 1 and 300),
    -- vertailumuoto: pienet kirjaimet, vain kirjaimet ja numerot
    otsikko_avain text not null check (length(otsikko_avain) between 1 and 300),
    -- vain uudet: sama jakso (nimi + kuvaus) tallennetaan kerran
    vain_uudet    boolean not null default true,
    created_by    uuid references profile(id) on delete set null,
    created_at    timestamptz not null default now(),
    unique (kanava_id, account_id, otsikko_avain)
);

-- Säännön ajastamat lähetykset (myös ohitetut uusinnat, jotta niitä ei käsitellä joka kierroksella).
create table oma_sarjasaanto_ajastus (
    saanto_id   uuid not null references oma_sarjasaanto(id) on delete cascade,
    alku        timestamptz not null,
    jakso_avain text,
    jf_ohjelma  text check (jf_ohjelma is null or jf_ohjelma ~ '^[0-9a-f]{32}$'),
    jf_ajastus  text check (jf_ajastus is null or jf_ajastus ~ '^[0-9a-f]{32}$'),
    tila        text not null default 'ajastettu' check (tila in ('ajastettu', 'uusinta')),
    created_at  timestamptz not null default now(),
    primary key (saanto_id, alku)
);

create index oma_sarjasaanto_ajastus_jakso on oma_sarjasaanto_ajastus (saanto_id, jakso_avain);

-- Tunnistuksen laji: elokuva (TMDb movie) tai sarja (TMDb tv).
alter table tallenne_tunnistus add column laji text not null default 'movie' check (laji in ('movie', 'tv'));
