-- Matrix-ilmoitukset (beta.21, päätös 31.10.2026: MX1 = A, MX2 = a). Median bottitunnus kertoo toivojalle
-- Matrixissa hylkäyksestä ja kirjastoon tulosta, kuten Median etusivun ilmoitus.
--
-- account.matrix_localpart: tilin omistajan Matrix-nimi ilman palvelinta (`aino` → @aino:example.org).
-- Tulee Authentikin väitteestä `matrix_localpart` kirjautuessa (sama käyttäjäattribuutti `matrix`, josta
-- MAS muodostaa Matrix-tunnuksen). Tyhjä väite ei kumoa aiempaa arvoa.
alter table account
    add column matrix_localpart text
        check (matrix_localpart is null or matrix_localpart ~ '^[a-z0-9._=/+-]{1,64}$');

-- Yksi huone tiliä kohden: vain botti ja tilin omistaja, salaamaton, ei federaatiota.
-- closed_at: omistaja poistui huoneesta tai hylkäsi kutsun. Silloin viestejä ei lähetetä eikä uutta
-- huonetta luoda (oma valinta kunnioitetaan); rivin poisto ottaa ilmoitukset uudelleen käyttöön.
create table matrix_huone (
    account_id   uuid primary key references account(id) on delete cascade,
    matrix_user  text not null,
    room_id      text not null,
    created_at   timestamptz not null default now(),
    closed_at    timestamptz
);

-- Mistä tilasta Matrix-viesti on jo lähetetty (tai ohitettu), jotta sama tapahtuma lähtee kerran.
alter table toive
    add column matrix_sent_status text,
    add column matrix_sent_at timestamptz;

-- Ennen beta.21:tä käsitellyistä toiveista ei lähetetä jälkikäteen viestejä.
update toive set matrix_sent_status = status where status in ('hylatty', 'kirjastossa');
