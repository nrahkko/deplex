#pragma once

#include <QNetworkAccessManager>
#include <QNetworkRequest>
#include <QQmlNetworkAccessManagerFactory>

#include "asetukset.h"

#ifndef DEPLEX_VERSIO
#define DEPLEX_VERSIO "0.0.0"
#endif

// Lisää laitetunnisteen (Authorization: Bearer) jokaiseen pyyntöön, joka menee omalle palvelimelle: QML:n
// XMLHttpRequest, Image-elementit ja 0.30.0:sta lataukset (lataaja.h). Muille palvelimille tunnistetta ei lähetetä.
class TunnisteNam : public QNetworkAccessManager {
public:
    TunnisteNam(Asetukset *a, QObject *parent) : QNetworkAccessManager(parent), m_asetukset(a) {}

protected:
    QNetworkReply *createRequest(Operation op, const QNetworkRequest &req, QIODevice *data) override {
        QNetworkRequest r(req);
        r.setRawHeader("User-Agent", QByteArray("DeplexSailfish/") + DEPLEX_VERSIO);
        if (m_asetukset->omaPalvelin(r.url()) && !m_asetukset->tunniste().isEmpty())
            r.setRawHeader("Authorization", QByteArray("Bearer ") + m_asetukset->tunniste().toUtf8());
        return QNetworkAccessManager::createRequest(op, r, data);
    }

private:
    Asetukset *m_asetukset;
};

class TunnisteNamTehdas : public QQmlNetworkAccessManagerFactory {
public:
    explicit TunnisteNamTehdas(Asetukset *a) : m_asetukset(a) {}
    QNetworkAccessManager *create(QObject *parent) override { return new TunnisteNam(m_asetukset, parent); }

private:
    Asetukset *m_asetukset;
};
