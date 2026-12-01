-- Profiilin oma kuva (beta.8, pyyntö 20.10.2026: "oma kuva siihen pyöreään"). Ydin tallentaa
-- vain itse uudelleenkoodaamansa 256 × 256 JPEG-kuvan: ei alkuperäistä tiedostoa eikä sen
-- metatietoja (esim. puhelimen kuvan sijaintitietoa). Poistuu profiilin mukana.
create table profile_avatar (
    profile_id  uuid primary key references profile(id) on delete cascade,
    image       bytea not null check (octet_length(image) between 100 and 131072),
    updated_at  timestamptz not null default now()
);
