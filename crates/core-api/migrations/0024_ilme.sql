-- beta.45 (päätös 7.11.2026, P-ILME A): profiilin ulkoasu.
-- korostus = oman teeman korostusväri (#rrggbb), pohja = oman teeman tausta (tumma / vaalea / laitteen mukaan),
-- koko = tekstin koko ja tiheys = korttien tiheys (kaksi viimeistä pätevät kaikissa teemoissa).
-- Rivin puuttuminen = oletukset (#e0bc68, tumma, normaali, väljä). Teeman valinta on yhä profile.theme ('oma' = tämä).
create table profile_ilme (
    profile_id uuid primary key references profile (id) on delete cascade,
    korostus text not null default '#e0bc68' check (korostus ~ '^#[0-9a-f]{6}$'),
    pohja text not null default 'tumma' check (pohja in ('tumma', 'vaalea', 'jarjestelma')),
    koko text not null default 'normaali' check (koko in ('normaali', 'suuri', 'suurin')),
    tiheys text not null default 'valja' check (tiheys in ('valja', 'tiivis')),
    updated_at timestamptz not null default now()
);
