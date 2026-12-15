-- Deplex 0.36.0 (Niila 15.12.2026): ylläpidosta lisättävät ja muokattavat linkkikortit (palvelut etusivulla ja
-- yläpalkin sovellusvalikossa). Ympäristön DEPLEX_MODULES-kortit pysyvät ympäristössä (lukittuina).
create table linkkikortti (
    id            uuid primary key default gen_random_uuid(),
    nimi          text not null check (char_length(nimi) between 1 and 60),
    osoite        text not null,
    -- Tyhjä = ei terveystarkistusta (kortti näkyy aina).
    terveys       text,
    kuvaus        text check (kuvaus is null or char_length(kuvaus) <= 120),
    kuvake        text not null default 'grid',
    vari          text check (vari is null or vari ~ '^#[0-9a-f]{6}$'),
    nakyvyys      text not null default 'kaikki' check (nakyvyys in ('kaikki', 'aikuiset', 'paaprofiili', 'valitut')),
    -- nakyvyys = 'valitut': nämä profiilit (poistettu profiili jää pois automaattisesti haussa).
    profiilit     uuid[] not null default '{}',
    vain_koti     boolean not null default false,
    poissa_viesti text check (poissa_viesti is null or char_length(poissa_viesti) <= 160),
    jarjestys     integer not null default 0,
    luotu         timestamptz not null default now(),
    muokattu      timestamptz not null default now()
);
