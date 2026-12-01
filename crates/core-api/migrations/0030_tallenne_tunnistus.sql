-- beta.61 (päätös 11.11.2026, valinta A): TV-tallenteiden tunnistus elokuviksi (TMDb Seerrin kautta).
-- Rivi per tallenne (Jellyfinin kohdetunniste, 32 heksamerkkiä). Tila:
--   auto        = tunnistettu itsestään (nimi vastasi täsmälleen)
--   ei_loytynyt = varmaa osumaa ei ollut; aikuisen profiili voi valita elokuvan
--   kasin       = aikuisen profiili valitsi elokuvan; automaatti ei korvaa
--   ei          = aikuisen profiili poisti tunnistuksen; automaatti ei korvaa
-- tiedot = TMDb:stä haetut näytettävät tiedot (nimi, vuosi, kuvaus, lajityypit, arvosana, kuvat, tekijät).
create table tallenne_tunnistus (
    item_id text primary key check (item_id ~ '^[0-9a-f]{32}$'),
    alkuperainen text not null,
    tila text not null check (tila in ('auto', 'ei_loytynyt', 'kasin', 'ei')),
    tmdb_id integer,
    tiedot jsonb,
    by_profile uuid references profile(id) on delete set null,
    updated_at timestamptz not null default now()
);
