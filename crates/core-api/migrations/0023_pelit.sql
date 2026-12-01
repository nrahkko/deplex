-- beta.44 (päätös 7.11.2026, P-PELI2): lapsiprofiilin pelirivit etusivulla.
-- 'kylla' = kaikki pelit, 'ei' = ei pelirivejä, 'ika' = vain pelit, joiden ikäraja (RomM:n ESRB/PEGI/…) on enintään
-- profiilin ikäraja. Rivin puuttuminen = 'ika'. Aikuiset ja pääprofiili näkevät aina kaikki pelit (RomM aukeaa heille).
create table profile_pelit (
    profile_id uuid primary key references profile (id) on delete cascade,
    tila text not null check (tila in ('kylla', 'ei', 'ika')),
    updated_at timestamptz not null default now()
);
