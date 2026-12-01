-- beta.55 (päätös 9.–10.11.2026):
-- Media TV -etätoiston "Salli aina": television (laiteistunto) vastaus toisen tilin lupakyselyyn. Kioskitelevisio ei
-- tarjoa "Salli aina" -valintaa, joten sille ei synny rivejä. Television poisto tai tilin poisto poistaa luvan.
create table etatoisto_lupa (
    tv_session uuid not null references session(id) on delete cascade,
    account_id uuid not null references account(id) on delete cascade,
    created_at timestamptz not null default now(),
    primary key (tv_session, account_id)
);
