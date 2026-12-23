-- Deplex 0.42.0: tekoälyavustajan kytkentä (MCP, `/mcp`). Oletuksena pois; kytkin on jarjestelma_asetus-taulussa
-- (ryhmä 'avustaja'). Tunnisteesta tallennetaan vain SHA-256. Kytkimen sammutus poistaa kaikki tunnisteet.
create table avustaja_tunniste (
    id         uuid primary key default gen_random_uuid(),
    account_id uuid not null references account (id) on delete cascade,
    nimi       text not null check (char_length(nimi) between 1 and 60),
    tiiviste   bytea not null unique,
    luotu      timestamptz not null default now(),
    vanhenee   timestamptz not null,
    kaytetty   timestamptz,
    kutsuja    bigint not null default 0
);
