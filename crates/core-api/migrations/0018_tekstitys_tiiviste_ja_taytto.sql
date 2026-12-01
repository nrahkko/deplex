-- Tekstitysten hash-täsmäys ja automaattinen täyttö (beta.40, päätös 4.11.2026: "A ensin ja sitten C").
--
-- 1) tekstitys_tiiviste: elokuvatiedoston OpenSubtitles-tiiviste ("moviehash": koko + kahden 64 kt:n palan summa).
--    Lasketaan kerran per tiedosto (kohde + koko); jos tiedosto vaihtuu, koko tai tiiviste muuttuu ja se lasketaan uudelleen.
-- 2) tekstitys_auto: täyttötyön muisti. Mitä kohteelle on tehty (osuma, ei löytynyt, lisätty, poistettu, virhe), jotta
--    sama kohde ei käy palveluntarjoajalla joka yö eikä käyttäjän poistamaa tekstitystä lisätä uudelleen.
-- 3) tekstitys_lisays.source saa arvon 'automaatti' (täyttötyön lisäämät; ei kuluta käsin lisäämisen palvelinrajaa).
create table tekstitys_tiiviste (
    item_id     text primary key check (item_id ~ '^[0-9a-f]{32}$'),
    size        bigint not null check (size > 0),
    hash        text not null check (hash ~ '^[0-9a-f]{16}$'),
    computed_at timestamptz not null default now()
);

create table tekstitys_auto (
    item_id       text primary key check (item_id ~ '^[0-9a-f]{32}$'),
    language      text not null default 'fin' check (language ~ '^[a-z]{3}$'),
    -- osuma = kuiva-ajossa löytyi täsmäävä tekstitys (ei ladattu); lisatty = ladattu ja lisätty;
    -- poistettu = käyttäjä poisti lisätyn (ei lisätä uudelleen); muut = ei tulosta, haetaan myöhemmin uudelleen.
    status        text not null check (status in ('osuma', 'ei_loytynyt', 'ei_tiivistetta', 'virhe', 'lisatty', 'poistettu')),
    mode          text not null check (mode in ('dry', 'on')),
    hits          integer not null default 0 check (hits >= 0),
    provider_file text check (provider_file is null or provider_file ~ '^[0-9]{1,20}$'),
    note          text check (note is null or char_length(note) <= 200),
    checked_at    timestamptz not null default now()
);
create index tekstitys_auto_tila on tekstitys_auto (status, checked_at);

alter table tekstitys_lisays drop constraint tekstitys_lisays_source_check;
alter table tekstitys_lisays add constraint tekstitys_lisays_source_check check (source in ('opensubtitles', 'tiedosto', 'automaatti'));
