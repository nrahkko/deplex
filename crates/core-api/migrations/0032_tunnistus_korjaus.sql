-- 1.1 (päätös 3.12.2026): kirjaston elokuvan tai sarjan tunnistuksen korjaus Jellyfinin omalla tunnistuksella.
-- Rivi per korjaus tai peruminen (peruu = perutun korjauksen id). Tiedot ja kuvat vaihtuvat Jellyfinissä kaikille.
--   kaynnissa   = Jellyfin päivittää kohdetta (sarjalla kaikki jaksot, voi kestää minuutteja)
--   valmis      = uudet tunnisteet kohteella
--   epaonnistui = Jellyfin ei hyväksynyt tai ei vahvistanut; virhe-sarakkeessa syy
-- tunnisteet = Jellyfinin ProviderIds (Tmdb, Imdb, Tvdb …). polku = tiedosto tai kansio: jos Jellyfin luo kohteen
-- uudelleen (esim. Radarr vaihtoi tiedoston), vahti tekee korjauksen uudelle kohteelle samasta paikasta.
create table tunnistus_korjaus (
    id uuid primary key default gen_random_uuid(),
    item_id text not null check (item_id ~ '^[0-9a-f]{32}$'),
    laji text not null check (laji in ('movie', 'series')),
    polku text,
    peruu uuid references tunnistus_korjaus(id) on delete set null,
    vanha_nimi text not null,
    vanha_vuosi integer,
    vanhat_tunnisteet jsonb not null default '{}',
    uusi_nimi text,
    uusi_vuosi integer,
    uudet_tunnisteet jsonb not null default '{}',
    tila text not null default 'kaynnissa' check (tila in ('kaynnissa', 'valmis', 'epaonnistui')),
    virhe text,
    tekija text not null,
    by_account uuid references account(id) on delete set null,
    by_profile uuid references profile(id) on delete set null,
    created_at timestamptz not null default now(),
    valmis_at timestamptz,
    peruttu_at timestamptz,
    matrix_ilmoitettu_at timestamptz
);
create index tunnistus_korjaus_kohde on tunnistus_korjaus (item_id, created_at desc);
-- Yksi korjaus kerrallaan kohdetta kohden.
create unique index tunnistus_korjaus_yksi_kesken on tunnistus_korjaus (item_id) where tila = 'kaynnissa';
