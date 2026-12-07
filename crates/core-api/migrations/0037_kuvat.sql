-- Kuvat (1.10, päätös 6.12.2026: B): Immichin kuvat Mediaan.
-- immich_avain: tilin pääprofiilin oma Immich-avain (vain lukuoikeudet), salattuna (ydin, at_rest-avain).
--   Avain on tilikohtainen: Immichin ylläpitäjäkään ei näe muiden käyttäjien kuvia, joten jokainen käyttää omaansa.
-- profile_kuva_albumi: albumit, jotka pääprofiili on sallinut tilin muille profiileille (alaprofiili näkee vain nämä).
create table if not exists immich_avain (
    account_id      uuid primary key references account(id) on delete cascade,
    avain           bytea not null,
    immich_user_id  text not null check (char_length(immich_user_id) between 1 and 64),
    immich_nimi     text not null default '' check (char_length(immich_nimi) <= 200),
    lisatty         timestamptz not null default now(),
    tarkistettu     timestamptz not null default now()
);

create table if not exists profile_kuva_albumi (
    profile_id  uuid not null references profile(id) on delete cascade,
    album_id    text not null check (char_length(album_id) = 36),
    nimi        text not null default '' check (char_length(nimi) <= 200),
    lisatty     timestamptz not null default now(),
    primary key (profile_id, album_id)
);
