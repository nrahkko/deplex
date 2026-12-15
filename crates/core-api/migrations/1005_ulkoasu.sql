-- Deplex 0.37.0: profiilin ulkoasu (skin). 'deplex' = nykyinen ulkoasu teemoineen; muut ovat sisäänrakennettuja
-- (teatteri, meripihka, keskiyo, turkoosi) tai ylläpitäjän asentamia paketteja (<DEPLEX_DATA_DIR>/ulkoasut/<id>).
-- Ylläpidon pakotus on jarjestelma_asetus-taulussa (ryhmä 'ulkoasu'); profiilin oma valinta säilyy sen alla.
alter table profile_ilme
    add column ulkoasu text not null default 'deplex' check (ulkoasu ~ '^[a-z0-9][a-z0-9-]{1,31}$');
