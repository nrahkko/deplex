-- Media 1.4 (päätös 3.12.2026, suunnitelma 4.4, P1 A): omat arviot, suositukset ja yksityisyys.
-- Taulut "if not exists": paluu 1.3.0:aan (deploy/0034_arviot_peruutus.sql) jättää arviot ja yksityisyysvalinnat
-- talteen, ja uusi käyttöönotto jatkaa niistä.

-- Profiilin oma arvio elokuvasta tai sarjasta: -1 = peukku alas, 1 = peukku ylös, 2 = rakastin.
-- Arvio näkyy vain profiilille itselleen (ei ylläpitoon eikä lokeihin) ja poistuu profiilin mukana.
-- `avain` = teos kuten uutuuksissa (elokuva:tmdb:…, sarja:tvdb:…): arvio näkyy saman elokuvan kaikissa versioissa.
create table if not exists arvio (
    profile_id  uuid not null references profile(id) on delete cascade,
    item_id     text not null check (item_id ~ '^[0-9a-f]{32}$'),
    avain       text check (avain is null or char_length(avain) <= 200),
    laji        text not null check (laji in ('elokuva', 'sarja')),
    arvo        smallint not null check (arvo in (-1, 1, 2)),
    aika        timestamptz not null default now(),
    primary key (profile_id, item_id)
);
create index if not exists arvio_avain on arvio (profile_id, avain) where avain is not null;

-- Profiilin yksityisyys. `keruu_pois` = "Älä kerää katseludataa, ei räätälöityjä suosituksia" (P1 A): katseluja ei
-- kirjata tilastoihin, profiili piilotetaan ylläpidon tilastoista ja Jellyfin-historiasta, eikä suosituksia tehdä.
-- `nollattu` = "Poista katseludata, nollaa suositukset": sitä vanhempia katseluja ei käytetä suosituksiin eikä näytetä
-- ylläpidon Jellyfin-historiassa (Jellyfinin katselukohdat ja katsottu-merkinnät voivat jäädä Jatka katselua -riviä
-- varten). Rivin puuttuminen = oletus (keruu päällä, ei nollausta).
create table if not exists yksityisyys (
    profile_id  uuid primary key references profile(id) on delete cascade,
    keruu_pois  boolean not null default false,
    nollattu    timestamptz,
    muutettu    timestamptz not null default now()
);

-- Etusivun rivit Sinulle ja Koska tykkäsit … myös omiin etusivumäärityksiin: Sinulle Uutta sinulle -rivin perään
-- (tai Palvelut-, Jatka katselua- ja Seuraavaksi-rivien perään), Koska tykkäsit … Oma lista -rivin perään (tai Sinulle-
-- rivin perään), jos tilaa on. Rivit näkyvät vain, kun suositeltavaa on; ne voi poistaa asetuksista.
update profile_home h
   set rows = (
        select jsonb_agg(x.e order by x.o)
          from (
                select t.e, t.o::numeric as o
                  from jsonb_array_elements(h.rows) with ordinality as t(e, o)
                union all
                select '{"kind": "sinulle"}'::jsonb,
                       coalesce((select max(t2.o) from jsonb_array_elements(h.rows) with ordinality as t2(e, o)
                                  where t2.e->>'kind' in ('services', 'resume', 'nextup', 'uutuudet')), 0)::numeric + 0.5
               ) x
       ),
       updated_at = now()
 where jsonb_typeof(h.rows) = 'array'
   and jsonb_array_length(h.rows) < 20
   and not exists (select 1 from jsonb_array_elements(h.rows) as t3(e) where t3.e->>'kind' = 'sinulle');

update profile_home h
   set rows = (
        select jsonb_agg(x.e order by x.o)
          from (
                select t.e, t.o::numeric as o
                  from jsonb_array_elements(h.rows) with ordinality as t(e, o)
                union all
                select '{"kind": "koska"}'::jsonb,
                       coalesce((select max(t2.o) from jsonb_array_elements(h.rows) with ordinality as t2(e, o)
                                  where t2.e->>'kind' in ('favorites', 'sinulle')), 0)::numeric + 0.5
               ) x
       ),
       updated_at = now()
 where jsonb_typeof(h.rows) = 'array'
   and jsonb_array_length(h.rows) < 20
   and not exists (select 1 from jsonb_array_elements(h.rows) as t3(e) where t3.e->>'kind' = 'koska');
