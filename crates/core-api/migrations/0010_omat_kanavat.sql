-- Omat kanavat (beta.27, päätös 1.11.2026: A, kaikki tilit, pääprofiili). Tilin pääprofiili lisää
-- M3U-listan ja valitsee siitä kanavat. Ne näkyvät vain saman tilin aikuisten profiileille, eivät
-- koskaan lapsen profiilille. Lähetys kulkee ytimen läpiviennillä eli palvelimen ja kodin yhteyden
-- kautta, joten uuden lähetyspalvelimen hyväksyy ylläpitäjä (palvelin välittää vain tarkistettuja
-- lähteitä; linja 9.10., 20.10. ja 1.11.2026).

-- Käyttäjän lisäämä lista. `lista` = jäsennetyt kanavat [{n, u, g, t}] (nimi, osoite, ryhmä,
-- tvg-id), enintään 5000. Päivitys korvaa listan; valitut kanavat eivät muutu itsestään.
create table oma_lahde (
    id          uuid primary key default gen_random_uuid(),
    account_id  uuid not null references account(id) on delete cascade,
    nimi        text not null check (length(nimi) between 1 and 80),
    osoite      text not null check (length(osoite) between 8 and 2048),
    lista       jsonb not null default '[]'::jsonb,
    ohitettu    integer not null default 0 check (ohitettu >= 0),
    haettu_at   timestamptz not null default now(),
    created_at  timestamptz not null default now(),
    unique (account_id, osoite)
);

-- Valittu kanava. Numerot 500–699 (kanavalistassa nykyisten ja muiden kanavien 1–199 perässä; kolme
-- numeroa, jotta TV-sovelluksen numeronäppäimet toimivat; enintään 200 kanavaa tiliä kohden).
-- toimii/syy: toistokokeen tulos (soittolista, ensimmäinen pala, läpiviennin säännöt).
create table oma_kanava (
    id          uuid primary key default gen_random_uuid(),
    account_id  uuid not null references account(id) on delete cascade,
    lahde_id    uuid not null references oma_lahde(id) on delete cascade,
    nimi        text not null check (length(nimi) between 1 and 120),
    osoite      text not null check (length(osoite) between 8 and 2048),
    palvelin    text not null check (length(palvelin) between 1 and 253),
    ryhma       text,
    numero      integer not null check (numero between 500 and 699),
    toimii      boolean,
    syy         text,
    testattu_at timestamptz,
    created_at  timestamptz not null default now(),
    unique (account_id, osoite),
    unique (account_id, numero)
);

create index oma_kanava_palvelin on oma_kanava (palvelin);

-- Lähetyspalvelimen hyväksyntä (ylläpitäjä). Kiinteän listan palvelimet (MEDIA_LIVETV_PASSTHROUGH)
-- ovat hyväksyttyjä ilman riviä. Ylläpitäjän oma lisäys hyväksytään samalla.
create table oma_palvelin (
    palvelin             text primary key check (length(palvelin) between 1 and 253),
    tila                 text not null default 'odottaa' check (tila in ('odottaa', 'hyvaksytty', 'hylatty')),
    pyytaja              uuid references account(id) on delete set null,
    pyydetty_at          timestamptz not null default now(),
    kasittelija          uuid references account(id) on delete set null,
    kasitelty_at         timestamptz,
    syy                  text check (syy is null or length(syy) <= 300),
    matrix_ilmoitettu_at timestamptz
);
