-- 1.3 (päätös 3.12.2026, suunnitelma 4.3, P2 = A): uutuusilmoitukset puhelimeen ja Uutta sinulle -rivi etusivulle.
--
-- uutuus: ydin kirjaa itse, milloin se näki kirjastossa uuden kohteen. Jellyfinin DateCreated voi olla tiedoston
-- luontiaika, ja tiedosto voi tulla kirjastoon vasta yöllisessä skannauksessa, joten siihen ei voi luottaa.
--   avain = mikä kohde on (TMDb, TVDb, IMDb, MusicBrainz tai sarja + kausi + jakso); null, kunnes metatiedot tulevat
--   uusi  = false: sama elokuva, sarja, jakso tai albumi oli jo kirjastossa toisella tunnisteella (toinen versio,
--           laadun päivitys, uudelleen luotu kohde). Niistä ei ilmoiteta.
--   nahty = milloin ydin näki kohteen ensimmäisen kerran (alustuksessa Jellyfinin DateCreated).
create table uutuus (
    item_id   text primary key,
    laji      text not null check (laji in ('movie', 'series', 'episode', 'album', 'game')),
    avain     text,
    kirjasto  text,
    sarja_id  text,
    nimi      text not null,
    alusta    text,
    ika       smallint,
    uusi      boolean not null,
    nahty     timestamptz not null default now()
);
create index uutuus_nahty on uutuus (nahty desc) where uusi;
create index uutuus_avain on uutuus (avain) where avain is not null;

-- Profiilin valinnat (koskevat puhelimen ilmoituksia ja Uutta sinulle -riviä). Rivin puuttuminen = oletukset.
-- jaksot: seuratut = vain sarjoista, joita profiili katsoo tai jotka ovat sen Oma listalla.
-- Hiljainen aika tasatunteina paikallista aikaa; alku = loppu = ei hiljaista aikaa.
create table uutuus_asetus (
    profile_id    uuid primary key references profile(id) on delete cascade,
    elokuvat      boolean not null default true,
    sarjat        boolean not null default true,
    jaksot        text not null default 'seuratut' check (jaksot in ('seuratut', 'kaikki', 'ei')),
    musiikki      boolean not null default true,
    pelit         boolean not null default true,
    hiljaa_alku   smallint not null default 22 check (hiljaa_alku between 0 and 23),
    hiljaa_loppu  smallint not null default 8 check (hiljaa_loppu between 0 and 23),
    updated_at    timestamptz not null default now()
);

-- Puhelimet, joihin profiilin ilmoitukset tulevat (laitteen istunto). Laitteen poisto poistaa tilauksen.
create table uutuus_laite (
    profile_id  uuid not null references profile(id) on delete cascade,
    session_id  uuid not null references session(id) on delete cascade,
    luotu       timestamptz not null default now(),
    kysytty     timestamptz,
    primary key (profile_id, session_id)
);
create index uutuus_laite_istunto on uutuus_laite (session_id);

-- Mistä on jo kerrottu tälle puhelimelle ja profiilille (kerran kohdetta kohden). Siivotaan 30 vrk:n jälkeen.
create table uutuus_ilmoitettu (
    session_id  uuid not null references session(id) on delete cascade,
    profile_id  uuid not null references profile(id) on delete cascade,
    item_id     text not null,
    aika        timestamptz not null default now(),
    primary key (session_id, profile_id, item_id)
);
create index uutuus_ilmoitettu_aika on uutuus_ilmoitettu (aika);

-- Uutta sinulle -rivin raja: edellisen käynnin loppu (käynti = etusivun lataukset alle tunnin välein).
create table uutuus_kaynti (
    profile_id  uuid primary key references profile(id) on delete cascade,
    edellinen   timestamptz not null,
    viimeksi    timestamptz not null
);

-- Uutta sinulle -rivi myös omiin etusivumäärityksiin: Palvelut-, Jatka katselua- ja Seuraavaksi-rivien perään
-- (alkuun, jos niitä ei ole), jos rivejä on alle 20. Rivi näkyy vain, kun uutta on; sen voi poistaa asetuksista.
update profile_home h
   set rows = (
        select jsonb_agg(x.e order by x.o)
          from (
                select t.e, t.o::numeric as o
                  from jsonb_array_elements(h.rows) with ordinality as t(e, o)
                union all
                select '{"kind": "uutuudet"}'::jsonb,
                       coalesce((select max(t2.o) from jsonb_array_elements(h.rows) with ordinality as t2(e, o)
                                  where t2.e->>'kind' in ('services', 'resume', 'nextup')), 0)::numeric + 0.5
               ) x
       ),
       updated_at = now()
 where jsonb_typeof(h.rows) = 'array'
   and jsonb_array_length(h.rows) < 20
   and not exists (select 1 from jsonb_array_elements(h.rows) as t3(e) where t3.e->>'kind' = 'uutuudet');
