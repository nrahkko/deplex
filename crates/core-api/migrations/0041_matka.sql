-- Deplex 0.28.0 (Median 1.14.0:sta, numero sama kuin Mediassa): matkaversiot offline-katseluun.
--
-- Versio = kohde + lähde (versio) + ääniraita; avain on niistä laskettu tiiviste (24 heksamerkkiä), ja se on myös
-- tiedostojen nimi matkakansiossa (valmis/<avain>.mp4, valmis/<avain>.<n>.vtt). Valmis versio jaetaan kaikille
-- profiileille, joille kohde näkyy. pyytaja = ensimmäinen pyytäjä (ylläpidon näkymää varten).
create table matka (
    avain          text primary key check (avain ~ '^[0-9a-f]{24}$'),
    item_id        text not null check (item_id ~ '^[0-9a-f]{32}$'),
    lahde_id       text not null,
    aani           integer,
    nimi           text not null,
    tapa           text not null check (tapa in ('kopio', 'muunnos')),
    tila           text not null default 'jonossa' check (tila in ('jonossa', 'valmis', 'virhe')),
    syy            text,
    arvio          bigint,
    koko           bigint,
    kesto_s        integer,
    kooderi        text,
    sekunnit       integer,
    tekstit_lahde  jsonb not null default '[]',
    tekstit        jsonb not null default '[]',
    pyytaja        uuid references profile(id) on delete set null,
    luotu          timestamptz not null default now(),
    valmis_at      timestamptz,
    kaytetty_at    timestamptz not null default now()
);

create index matka_item on matka (item_id);
create index matka_kaytetty on matka (kaytetty_at) where tila = 'valmis';
