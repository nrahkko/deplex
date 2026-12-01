-- Tekstitysten haku ja lisäys (beta.39, päätös 4.11.2026): käyttäjä lisää elokuvaan tai jaksoon tekstityksen
-- OpenSubtitlesista tai omasta tiedostosta. Tekstitys itse tallentuu Jellyfiniin (sen oma metatietokansio, media
-- pysyy vain luku -tilassa). Tämä taulu muistaa, kuka lisäsi mitä, jotta ydin voi
--   1) rajata päivittäiset lisäykset (profiili ja palvelin; OpenSubtitlesin ilmainen tili antaa 20 latausta/vrk),
--   2) poistaa vain itse lisätyt tekstitykset (Jellyfinin poisto koskisi mitä tahansa ulkoista raitaa), ja
--   3) liittää tekstityksen uudelleen, jos kohde vaihtuu (kopio `content`, V2).
-- Numero 17: 16 on varattu Deplexin paikallisille tileille (J3), jotta sama sisältö pysyy samassa numerossa.
create table tekstitys_lisays (
    id               uuid primary key default gen_random_uuid(),
    item_id          text not null check (item_id ~ '^[0-9a-f]{32}$'),
    kind             text not null check (kind in ('movie', 'episode')),
    tmdb_id          integer,
    language         text not null check (language ~ '^[a-z]{3}$'),
    hearing_impaired boolean not null default false,
    source           text not null check (source in ('opensubtitles', 'tiedosto')),
    provider_file    text check (provider_file is null or provider_file ~ '^[0-9]{1,20}$'),
    release_name     text check (release_name is null or char_length(release_name) <= 300),
    sha256           text not null check (sha256 ~ '^[0-9a-f]{64}$'),
    bytes            integer not null check (bytes > 0),
    cues             integer not null check (cues > 0),
    -- Normalisoitu SRT (UTF-8), enintään 2 Mt (ydin tarkistaa).
    content          text not null,
    -- Tiedoston nimi Jellyfinin metatietokansiossa; tyhjä, kunnes raita on ilmestynyt.
    jf_name          text check (jf_name is null or char_length(jf_name) <= 400),
    -- V2: viive-säädin (ms, + = tekstitys myöhemmin).
    offset_ms        integer not null default 0 check (offset_ms between -600000 and 600000),
    account_id       uuid references account(id) on delete set null,
    profile_id       uuid references profile(id) on delete set null,
    profile_name     text not null,
    created_at       timestamptz not null default now(),
    deleted_at       timestamptz
);

create index tekstitys_lisays_kohde on tekstitys_lisays (item_id) where deleted_at is null;
create index tekstitys_lisays_profiili on tekstitys_lisays (profile_id, created_at desc);
create index tekstitys_lisays_lahde on tekstitys_lisays (source, created_at desc);
-- Sama palveluntarjoajan tiedosto samalle kohteelle vain kerran (kilpailutilanteessa kaksi nopeaa napautusta).
create unique index tekstitys_lisays_uniikki on tekstitys_lisays (item_id, source, provider_file)
    where deleted_at is null and provider_file is not null;
