-- Kappaletoiveet Radiopajaan (1.8, päätös 5.12.2026: P-RADIO1–5 = B, B, B, A, A).
-- Toive lähtee Radiopajalle heti: se odottaa, että kappale soi radiossa, ja leikkaa sen talteen. Nettihaku
-- (Radiopajan päiväkiintiön puitteissa) vaatii luvan: ylläpitäjän pääprofiililla lupa tulee heti, muilla
-- ylläpitäjä antaa sen Mediassa (`lupa`). Valmis kappale tulee Jellyfinin kirjastoon "Radiopaja", jota lasten
-- profiilit eivät oletuksena näe (P-RADIO4); siksi lapsiprofiilit eivät voi toivoa kappaleita.
create table if not exists radiotoive (
    id              uuid primary key default gen_random_uuid(),
    account_id      uuid not null references account(id) on delete cascade,
    profile_id      uuid references profile(id) on delete set null,
    profile_name    text not null,
    artist          text not null check (char_length(artist) between 1 and 120),
    title           text not null check (char_length(title) between 1 and 160),
    -- Radiopajan toiveen numero; puuttuu, jos lähetys Radiopajaan ei (vielä) onnistunut.
    radio_id        integer,
    status          text not null default 'radiossa'
                    check (status in ('radiossa', 'kirjastossa', 'hylatty', 'ei_loytynyt')),
    lupa            boolean not null default false,
    -- Radiopajan viimeisin tilateksti toivojalle ("Odottaa radiosta", "Haetaan netistä huomenna …").
    vaihe           text check (vaihe is null or char_length(vaihe) <= 300),
    reason          text check (reason is null or char_length(reason) <= 500),
    item_id         text,
    created_at      timestamptz not null default now(),
    decided_at      timestamptz,
    decided_by      uuid references account(id) on delete set null,
    available_at    timestamptz,
    notice_seen_at  timestamptz
);

create index if not exists radiotoive_tila on radiotoive (status, created_at desc);
create index if not exists radiotoive_profiili on radiotoive (profile_id, created_at desc);
create unique index if not exists radiotoive_radio on radiotoive (radio_id) where radio_id is not null;
