-- Deplex 0.10.0: kehitysideat samaan tauluun kuin vikailmoitukset (Niilan valinta B 4.12.2026: oma kohta valikossa,
-- sama ylläpidon näkymä). Ideaan ei liitetä teknisiä tietoja; `category` on silloin aihe (ilmoitus.rs: IDEA_TOPICS).
alter table bug_report
    add column kind text not null default 'vika' check (kind in ('vika', 'idea')),
    -- Ylläpitäjä avasi "Lähetä kehittäjille" -lomakkeen (GitHub). Vain merkintä: lähetys tapahtuu ylläpitäjän selaimessa.
    add column forwarded_at timestamptz;

create index bug_report_laji on bug_report (kind, created_at desc);
