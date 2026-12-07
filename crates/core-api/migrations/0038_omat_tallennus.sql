-- 1.11.0 (päätös 7.12.2026, A): omien ja jaettujen kanavien tallennus Jellyfinin DVR:llä.
--
-- Ydin antaa Jellyfinille M3U-listan tallennettavista omista kanavista. Jokainen kanava saa pysyvän
-- piilotetun numeron (10000–), jolla Jellyfinin kanava yhdistetään omaan kanavaan. Numero säilyy, vaikka
-- kanava välillä putoaisi listalta (palvelin odottaa hyväksyntää, kanava muuttuu yksityiseksi).
create sequence oma_kanava_tallennus_nro as integer start with 10000 minvalue 10000 maxvalue 99999;

alter table oma_kanava
    add column tallennus_nro integer unique check (tallennus_nro is null or tallennus_nro between 10000 and 99999);

-- Jellyfinin kanava → oma kanava ja sen omistajatili. Tallenteet ja ajastukset rajataan tämän avulla
-- (oman kanavan tallenne näkyy vain kanavan katsojille), myös sen jälkeen kun kanava on poistettu tai
-- tallennus kytketty pois (Jellyfin muistaa tallenteen kanavan tunnisteen). Ei viiteavaimia: rivi säilyy
-- kanavan poiston yli, jotta tallenne ei muutu kaikkien nähtäväksi.
create table oma_tallennus_kanava (
    jf_kanava   text primary key check (jf_kanava ~ '^[0-9a-f]{32}$'),
    kanava_id   uuid not null,
    account_id  uuid not null,
    created_at  timestamptz not null default now()
);

create index oma_tallennus_kanava_kanava on oma_tallennus_kanava (kanava_id);
