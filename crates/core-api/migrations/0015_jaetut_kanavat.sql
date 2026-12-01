-- beta.37 (päätös 2.11.2026, P1 A, P2 A): oman kanavan julkaisu kaikille tileille. Omistaja ehdottaa
-- (odottaa), ylläpitäjä hyväksyy (jaettu); ylläpitäjän omat kanavat jaetaan heti. Jaetut kanavat näkyvät
-- kaikkien tilien aikuisprofiileille numeroilla 700–799 (yhteinen alue), eivät lapsille. Yksityistä
-- kanavaa ei voi jakaa.
alter table oma_kanava
    add column jaettu text not null default 'ei' check (jaettu in ('ei', 'odottaa', 'jaettu', 'hylatty')),
    add column jaettu_numero integer check (jaettu_numero is null or jaettu_numero between 700 and 799),
    add column jaettu_pyydetty_at timestamptz,
    add column jaettu_kasitelty_at timestamptz,
    add column jaettu_kasittelija uuid references account(id) on delete set null,
    add column jaettu_syy text check (jaettu_syy is null or length(jaettu_syy) <= 300),
    add column jaettu_matrix_ilmoitettu_at timestamptz;

create unique index oma_kanava_jaettu_numero on oma_kanava (jaettu_numero) where jaettu_numero is not null;
