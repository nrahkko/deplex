-- Deplex 0.38.0: tekoäly, osa A (merkityshaku). Kaikki tekoälyn tiedot ovat näissä tauluissa; kun tekoäly
-- poistetaan palvelimelta (ei DEPLEX_AI_URL:ää), ydin tyhjentää ai_upotus-taulun käynnistyessään.
--
-- ai_upotus: elokuvien ja sarjojen upotukset (8-bittiset, normalisoidut vektorit). tiiviste = kohteen tekstin
-- SHA-256: muuttumaton kohde ei mene mallille uudelleen. malli = mallin nimi; mallin vaihto rakentaa uudelleen.
create table ai_upotus (
    item_id    text primary key,
    malli      text not null,
    tiiviste   bytea not null,
    vektori    bytea not null,
    paivitetty timestamptz not null default now()
);

-- Profiilin oma valinta: rivin puuttuminen = käytössä (kun palvelimella on tekoäly ja ylläpito on sallinut sen).
create table profile_tekoaly (
    profile_id uuid primary key references profile (id) on delete cascade,
    kaytossa   boolean not null,
    paivitetty timestamptz not null default now()
);
