#pragma once

// 0.30.0: offline-lataukset Sailfishissa (matkaversiot, ks. ytimen matkaversio.rs ja docs/offline.md).
//
// QML pyytää palvelinta valmistelemaan matkaversion (js/api.js) ja antaa valmiin version osoitteet tälle luokalle.
// Lataaja hakee videon, tekstitykset ja julisteen sovelluksen omaan kansioon (~/.local/share/<organisaatio>/<sovellus>/
// lataukset, jonne Sailjail sallii kirjoittaa) yksi kerrallaan. Keskeytynyt lataus jatkuu Range-pyynnöllä. Pyynnöt
// kulkevat TunnisteNamin kautta, joten laitetunniste lisätään C++:ssa eikä se näy QML:lle.
//
// Turvallisuus: osoitteiden pitää olla oman palvelimen polkuja (/api/…), avain on 24 heksamerkkiä ja tiedostonimet
// muodostetaan avaimesta. Toimii Qt 5.6:lla (Sailfish OS 5).

#include <QDateTime>
#include <QElapsedTimer>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QObject>
#include <QPointer>
#include <QRegExp>
#include <QStandardPaths>
#include <QStorageInfo>
#include <QUrl>
#include <QVariant>

#include "asetukset.h"

class Lataaja : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList lista READ lista NOTIFY muuttui)
    Q_PROPERTY(double nopeus READ nopeus NOTIFY muuttui)
    Q_PROPERTY(qint64 vapaa READ vapaa NOTIFY muuttui)

public:
    Lataaja(Asetukset *asetukset, QNetworkAccessManager *nam, QObject *parent = nullptr, const QString &kansio = QString())
        : QObject(parent), m_asetukset(asetukset), m_nam(nam) {
        m_kansio = kansio.isEmpty() ? QStandardPaths::writableLocation(QStandardPaths::AppDataLocation) + QStringLiteral("/lataukset") : kansio;
        QDir().mkpath(m_kansio);
        QFile f(m_kansio + QStringLiteral("/lataukset.json"));
        if (f.open(QIODevice::ReadOnly)) m_lista = QJsonDocument::fromJson(f.readAll()).array();
        tarkista();
    }

    static bool kelvollinenAvain(const QString &a) { return QRegExp(QStringLiteral("[0-9a-f]{24}")).exactMatch(a); }

    QString kansio() const { return m_kansio; }
    QVariantList lista() const { return m_lista.toVariantList(); }
    double nopeus() const { return m_nopeus; }
    qint64 vapaa() const { return QStorageInfo(m_kansio).bytesAvailable(); }

    /** Lisää tai jatkaa latauksen: { avain, itemId, lahdeId, nimi, tyyppi, sarja, kesto, video, tekstit: [{ n, kieli,
     *  nimi, osoite }], juliste }. Osoitteet ovat oman palvelimen polkuja. Palauttaa virheen tai tyhjän. */
    Q_INVOKABLE QString lisaa(const QVariantMap &t) {
        const QString avain = t.value("avain").toString();
        if (!kelvollinenAvain(avain)) return QStringLiteral("virheellinen avain");
        if (!polku(t.value("video").toString()).isValid()) return QStringLiteral("osoite ei ole tämän palvelimen");
        QJsonArray tekstit;
        for (const QVariant &v : t.value("tekstit").toList()) {
            const QVariantMap x = v.toMap();
            const int n = x.value("n").toInt();
            if (n < 0 || n > 7 || !polku(x.value("osoite").toString()).isValid()) continue;
            QJsonObject o;
            o["n"] = n;
            o["kieli"] = x.value("kieli").toString().left(16);
            o["nimi"] = x.value("nimi").toString().left(80);
            o["pakotettu"] = x.value("pakotettu").toBool();
            o["osoite"] = x.value("osoite").toString();
            o["tiedosto"] = QStringLiteral("%1.%2.vtt").arg(avain).arg(n);
            tekstit.append(o);
        }
        const QString juliste = t.value("juliste").toString();
        int i = indeksi(avain);
        QJsonObject l = i >= 0 ? m_lista.at(i).toObject() : QJsonObject();
        if (i >= 0 && (l["tila"].toString() == "valmis" || l["tila"].toString() == "ladataan")) return QString();
        l["avain"] = avain;
        l["itemId"] = t.value("itemId").toString().left(64);
        l["lahdeId"] = t.value("lahdeId").toString().left(64);
        l["nimi"] = t.value("nimi").toString().left(200);
        l["tyyppi"] = t.value("tyyppi").toString().left(32);
        l["sarja"] = t.value("sarja").toString().left(200);
        l["kesto"] = t.value("kesto").toDouble();
        l["video"] = t.value("video").toString();
        l["tekstit"] = tekstit;
        l["juliste"] = polku(juliste).isValid() ? juliste : QString();
        l["tila"] = QStringLiteral("jonossa");
        l["virhe"] = QString();
        l["tauko"] = false;
        l["palvelin"] = m_asetukset->palvelin();
        if (!l.contains("lisatty")) l["lisatty"] = double(QDateTime::currentMSecsSinceEpoch());
        if (!l.contains("kohta")) {
            l["kohta"] = 0.0;
            l["katsottu"] = false;
            l["synkronoitava"] = false;
        }
        l["ladattu"] = double(QFileInfo(osa(avain)).size());
        if (i >= 0) m_lista.replace(i, l);
        else m_lista.append(l);
        tallenna();
        aja();
        return QString();
    }

    Q_INVOKABLE void pysayta(const QString &avain) {
        muuta(avain, [](QJsonObject &l) {
            l["tauko"] = true;
            if (l["tila"].toString() == "jonossa") l["tila"] = QStringLiteral("pysaytetty");
        });
        if (m_nyt == avain && m_vastaus) m_vastaus->abort();
    }

    /** Pysäytetty, epäonnistunut tai muistista kadonnut lataus uudelleen jonoon (tallennetuilla osoitteilla). */
    Q_INVOKABLE void jatka(const QString &avain) {
        muuta(avain, [](QJsonObject &l) {
            if (l["tila"].toString() == "valmis" || l["tila"].toString() == "ladataan") return;
            l["tila"] = QStringLiteral("jonossa");
            l["tauko"] = false;
            l["virhe"] = QString();
        });
        aja();
    }

    Q_INVOKABLE void poista(const QString &avain) {
        if (!kelvollinenAvain(avain)) return;
        if (m_nyt == avain && m_vastaus) {
            m_poistettu = avain;
            m_vastaus->abort();
        }
        int i = indeksi(avain);
        if (i >= 0) m_lista.removeAt(i);
        tallenna();
        siivoa();
        emit muuttui();
    }

    Q_INVOKABLE void kohta(const QString &avain, double sekunnit, bool loppu) {
        if (sekunnit < 0) return;
        muuta(avain, [=](QJsonObject &l) {
            l["kohta"] = loppu ? 0.0 : double(qint64(sekunnit));
            l["katsottu"] = loppu;
            l["synkronoitava"] = true;
        });
    }

    Q_INVOKABLE void synkronoitu(const QString &avain) {
        muuta(avain, [](QJsonObject &l) { l["synkronoitava"] = false; });
    }

    /** Videon paikallinen osoite soittimelle (tyhjä, jos ei valmis). */
    Q_INVOKABLE QString video(const QString &avain) const {
        const int i = indeksi(avain);
        if (i < 0 || m_lista.at(i).toObject()["tila"].toString() != "valmis") return QString();
        return QUrl::fromLocalFile(m_kansio + "/" + avain + ".mp4").toString();
    }

    /** Tekstitys tiedostosta (WebVTT) soittimen omaan piirtoon. */
    Q_INVOKABLE QString teksti(const QString &avain, int n) const {
        if (!kelvollinenAvain(avain) || n < 0 || n > 7) return QString();
        QFile f(QStringLiteral("%1/%2.%3.vtt").arg(m_kansio, avain).arg(n));
        if (!f.open(QIODevice::ReadOnly) || f.size() > 10 * 1024 * 1024) return QString();
        return QString::fromUtf8(f.readAll());
    }

    Q_INVOKABLE QString juliste(const QString &avain) const {
        const QString p = m_kansio + "/" + avain + ".jpg";
        return kelvollinenAvain(avain) && QFile::exists(p) ? QUrl::fromLocalFile(p).toString() : QString();
    }

    /** Eheys: valmiit ilman tiedostoa puuttuviksi, kesken jääneet pysäytetyiksi. */
    Q_INVOKABLE void tarkista() {
        for (int i = 0; i < m_lista.size(); i++) {
            QJsonObject l = m_lista.at(i).toObject();
            const QString tila = l["tila"].toString();
            if ((tila == "ladataan" || tila == "jonossa") && m_nyt != l["avain"].toString()) l["tila"] = QStringLiteral("pysaytetty");
            if (tila == "valmis") {
                const qint64 koko = QFileInfo(m_kansio + "/" + l["avain"].toString() + ".mp4").size();
                bool ok = koko > 0 && koko == qint64(l["koko"].toDouble());
                for (const QJsonValue &t : l["tekstit"].toArray())
                    if (!QFile::exists(m_kansio + "/" + t.toObject()["tiedosto"].toString())) ok = false;
                if (!ok) {
                    l["tila"] = QStringLiteral("puuttuu");
                    l["ladattu"] = 0.0;
                }
            }
            m_lista.replace(i, l);
        }
        tallenna();
    }

signals:
    void muuttui();
    void valmis(const QString &avain);

private:
    QUrl polku(const QString &p) const {
        // Ytimen rajapinta (/api/) ja kuvat (/img/), ei muuta; ".." ei koskaan.
        if (!(p.startsWith(QStringLiteral("/api/")) || p.startsWith(QStringLiteral("/img/"))) || p.contains(QStringLiteral(".."))) return QUrl();
        const QUrl u(m_asetukset->palvelin() + p);
        return u.isValid() && m_asetukset->omaPalvelin(u) ? u : QUrl();
    }

    QString osa(const QString &avain) const { return m_kansio + "/" + avain + ".mp4.osa"; }

    int indeksi(const QString &avain) const {
        for (int i = 0; i < m_lista.size(); i++)
            if (m_lista.at(i).toObject()["avain"].toString() == avain) return i;
        return -1;
    }

    template <typename F> void muuta(const QString &avain, F f) {
        const int i = indeksi(avain);
        if (i < 0) return;
        QJsonObject l = m_lista.at(i).toObject();
        f(l);
        m_lista.replace(i, l);
        tallenna();
    }

    void tallenna() {
        QFile f(m_kansio + QStringLiteral("/lataukset.json.tmp"));
        if (f.open(QIODevice::WriteOnly)) {
            f.write(QJsonDocument(m_lista).toJson(QJsonDocument::Compact));
            f.close();
            QFile::remove(m_kansio + QStringLiteral("/lataukset.json"));
            f.rename(m_kansio + QStringLiteral("/lataukset.json"));
        }
        emit muuttui();
    }

    void siivoa() {
        QStringList tunnetut;
        for (const QJsonValue &v : m_lista) tunnetut << v.toObject()["avain"].toString();
        for (const QString &nimi : QDir(m_kansio).entryList(QDir::Files)) {
            const QString a = nimi.section('.', 0, 0);
            if (kelvollinenAvain(a) && !tunnetut.contains(a)) QFile::remove(m_kansio + "/" + nimi);
        }
    }

    /** Jono: seuraava jonossa oleva, jos mikään ei ole kesken. */
    void aja() {
        if (!m_nyt.isEmpty()) return;
        for (const QJsonValue &v : m_lista) {
            const QJsonObject l = v.toObject();
            if (l["tila"].toString() == "jonossa" && !l["tauko"].toBool()) {
                aloitaVideo(l);
                return;
            }
        }
        m_nopeus = 0;
        emit muuttui();
    }

    void aloitaVideo(const QJsonObject &l) {
        m_nyt = l["avain"].toString();
        m_liitteet.clear();
        for (const QJsonValue &t : l["tekstit"].toArray())
            m_liitteet << qMakePair(t.toObject()["osoite"].toString(), t.toObject()["tiedosto"].toString());
        if (!l["juliste"].toString().isEmpty()) m_liitteet << qMakePair(l["juliste"].toString() + (l["juliste"].toString().contains('?') ? "&w=400" : "?w=400"), m_nyt + ".jpg");
        muuta(m_nyt, [](QJsonObject &x) { x["tila"] = QStringLiteral("ladataan"); x["virhe"] = QString(); });
        m_tiedosto.reset(new QFile(osa(m_nyt)));
        m_alku = m_tiedosto->size();
        if (!m_tiedosto->open(QIODevice::WriteOnly | QIODevice::Append)) {
            lopeta(QStringLiteral("tiedostoa ei voi kirjoittaa"));
            return;
        }
        QNetworkRequest r(polku(l["video"].toString()));
        if (m_alku > 0) r.setRawHeader("Range", QByteArray("bytes=") + QByteArray::number(m_alku) + "-");
        m_ajastin.start();
        m_viimeTavut = m_alku;
        m_vastaus = m_nam->get(r);
        connect(m_vastaus, &QNetworkReply::readyRead, this, &Lataaja::luettu);
        connect(m_vastaus, &QNetworkReply::finished, this, &Lataaja::videoValmis);
    }

    void luettu() {
        if (!m_vastaus || !m_tiedosto) return;
        const int tila = m_vastaus->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (tila == 200 && m_alku > 0) {
            // Palvelin ei jatkanut kohdasta: alusta.
            m_tiedosto->resize(0);
            m_alku = 0;
        } else if (tila != 200 && tila != 206) {
            return;
        }
        if (m_koko == 0) {
            const QByteArray alue = m_vastaus->rawHeader("Content-Range");
            m_koko = alue.isEmpty() ? m_vastaus->header(QNetworkRequest::ContentLengthHeader).toLongLong() : alue.mid(alue.lastIndexOf('/') + 1).toLongLong();
        }
        m_tiedosto->write(m_vastaus->readAll());
        if (m_ajastin.elapsed() >= 500) {
            const qint64 nyt = m_tiedosto->size();
            m_nopeus = double(nyt - m_viimeTavut) * 1000.0 / double(m_ajastin.restart());
            m_viimeTavut = nyt;
            const QString a = m_nyt;
            const qint64 koko = m_koko;
            const int i = indeksi(a);
            if (i >= 0) {
                QJsonObject l = m_lista.at(i).toObject();
                l["ladattu"] = double(nyt);
                l["koko"] = double(koko);
                m_lista.replace(i, l);
                emit muuttui();
            }
        }
    }

    void videoValmis() {
        if (!m_vastaus) return;
        luettu();
        const int tila = m_vastaus->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const bool keskeytetty = m_vastaus->error() == QNetworkReply::OperationCanceledError;
        const QString virhe = m_vastaus->error() != QNetworkReply::NoError ? m_vastaus->errorString() : QString();
        m_vastaus->deleteLater();
        m_vastaus = nullptr;
        m_tiedosto->close();
        const qint64 koko = m_tiedosto->size();
        if (m_poistettu == m_nyt) {
            QFile::remove(osa(m_nyt));
            m_poistettu.clear();
            lopeta(QString(), true);
            return;
        }
        if (keskeytetty) {
            muuta(m_nyt, [](QJsonObject &l) { l["tila"] = QStringLiteral("pysaytetty"); });
            lopeta(QString(), true);
            return;
        }
        if (tila == 416 && koko > 0) {
            // Osa oli jo kokonainen.
            m_koko = koko;
        } else if (!virhe.isEmpty() || (tila != 200 && tila != 206)) {
            lopeta(virhe.isEmpty() ? QStringLiteral("palvelin vastasi %1").arg(tila) : virhe);
            return;
        }
        if (m_koko <= 0 || koko != m_koko) {
            lopeta(QStringLiteral("lataus katkesi (%1 / %2)").arg(koko).arg(m_koko));
            return;
        }
        const QString valmis = m_kansio + "/" + m_nyt + ".mp4";
        QFile::remove(valmis);
        if (!QFile::rename(osa(m_nyt), valmis)) {
            lopeta(QStringLiteral("tiedostoa ei voitu nimetä"));
            return;
        }
        const qint64 k = m_koko;
        muuta(m_nyt, [=](QJsonObject &l) { l["koko"] = double(k); l["ladattu"] = double(k); });
        seuraavaLiite();
    }

    void seuraavaLiite() {
        if (m_liitteet.isEmpty()) {
            const QString a = m_nyt;
            muuta(a, [this, a](QJsonObject &l) {
                l["tila"] = QStringLiteral("valmis");
                if (!QFile::exists(m_kansio + "/" + a + ".jpg")) l["juliste"] = QString();
            });
            emit valmis(a);
            lopeta(QString(), true);
            return;
        }
        const QPair<QString, QString> liite = m_liitteet.takeFirst();
        const bool juliste = liite.second.endsWith(QStringLiteral(".jpg"));
        QNetworkReply *v = m_nam->get(QNetworkRequest(polku(liite.first)));
        m_vastaus = v;
        connect(v, &QNetworkReply::finished, this, [this, v, liite, juliste]() {
            v->deleteLater();
            m_vastaus = nullptr;
            const QByteArray data = v->readAll();
            const int tila = v->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
            if (v->error() == QNetworkReply::OperationCanceledError) {
                if (m_poistettu == m_nyt) {
                    m_poistettu.clear();
                    siivoa();
                    lopeta(QString(), true);
                } else {
                    muuta(m_nyt, [](QJsonObject &l) { l["tila"] = QStringLiteral("pysaytetty"); });
                    lopeta(QString(), true);
                }
                return;
            }
            if (tila >= 200 && tila < 300 && data.size() <= 10 * 1024 * 1024) {
                QFile f(m_kansio + "/" + liite.second);
                if (f.open(QIODevice::WriteOnly)) f.write(data);
            } else if (!juliste) {
                lopeta(QStringLiteral("tekstitystä ei saatu (%1)").arg(tila));
                return;
            }
            seuraavaLiite();
        });
    }

    void lopeta(const QString &virhe, bool ok = false) {
        if (!ok && !m_nyt.isEmpty()) {
            const QString v = virhe;
            muuta(m_nyt, [v](QJsonObject &l) { l["tila"] = QStringLiteral("virhe"); l["virhe"] = v.left(300); });
        }
        m_nyt.clear();
        m_koko = 0;
        m_tiedosto.reset();
        aja();
    }

    Asetukset *m_asetukset;
    QNetworkAccessManager *m_nam;
    QString m_kansio;
    QJsonArray m_lista;
    QString m_nyt;
    QString m_poistettu;
    QPointer<QNetworkReply> m_vastaus;
    QScopedPointer<QFile> m_tiedosto;
    QList<QPair<QString, QString>> m_liitteet;
    qint64 m_alku = 0;
    qint64 m_koko = 0;
    qint64 m_viimeTavut = 0;
    double m_nopeus = 0;
    QElapsedTimer m_ajastin;
};
