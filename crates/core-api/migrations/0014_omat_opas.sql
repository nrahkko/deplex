-- beta.35 (päätös 2.11.2026, A): kanavakohtainen ohjelmaopas omille kanaville. Käyttäjä valitsee
-- kanavalle opaslähteen iptv-org:n luettelosta (site + site_id). Ydin kirjoittaa valinnoista yhden
-- channels.xml-tiedoston, jonka media-epg-kontti (iptv-org/epg) hakee ulkoa ajastetusti; ydin lukee
-- syntyneen guide.xml:n ja näyttää ohjelmat vain saman tilin aikuisille profiileille (kuten kanavat).

-- Kanavan opasvalinta. `avain` = oppaan kanavatunniste channels.xml:ssä ja guide.xml:ssä
-- ("oma-" + 16 heksamerkkiä sivustosta ja tunnisteesta): sama lähde eri tileillä haetaan kerran.
create table oma_opas (
    kanava_id   uuid primary key references oma_kanava(id) on delete cascade,
    account_id  uuid not null references account(id) on delete cascade,
    site        text not null check (length(site) between 3 and 80),
    site_id     text not null check (length(site_id) between 1 and 200),
    lang        text not null check (lang ~ '^[a-z]{2,3}$'),
    avain       text not null check (avain ~ '^oma-[0-9a-f]{16}$'),
    nimi        text not null check (length(nimi) between 1 and 120),
    created_at  timestamptz not null default now()
);

create index oma_opas_avain on oma_opas (avain);

-- Oppaan ohjelmat lähdeavaimittain (guide.xml). Siivotaan 6 tuntia päättymisen jälkeen ja kun
-- avainta ei enää valita.
create table oma_ohjelma (
    avain    text not null,
    alku     timestamptz not null,
    loppu    timestamptz not null,
    otsikko  text not null check (length(otsikko) between 1 and 300),
    kuvaus   text check (kuvaus is null or length(kuvaus) <= 2000),
    luokka   text check (luokka is null or length(luokka) <= 60),
    primary key (avain, alku)
);

create index oma_ohjelma_loppu on oma_ohjelma (loppu);

-- Haun tila ylläpidolle: channels_sha256, guide_haettu, guide_ohjelmia, guide_virhe, guide_etag.
create table oma_opas_tila (
    avain       text primary key,
    arvo        text not null,
    paivitetty  timestamptz not null default now()
);
