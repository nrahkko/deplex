#pragma once
// 0.30.0: sovelluksen päivitys palvelimen versioon. Ilmoitus ja päätös ovat käyttäjän: tämä vain lataa paketin
// julkaisusta, tarkistaa sen SHA256SUMSia vasten ja tallentaa Lataukset-kansioon, josta järjestelmän asennusohjelma
// avaa sen (QML: Qt.openUrlExternally). Laitetunnistetta ei lähetetä: oma verkkoyhteys ilman Authorization-otsaketta.

#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QObject>
#include <QRegExp>
#include <QStandardPaths>
#include <QUrl>

class Paivitys : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString tila READ tila NOTIFY muuttui)
    Q_PROPERTY(double edistys READ edistys NOTIFY muuttui)
    Q_PROPERTY(QString tiedosto READ tiedosto NOTIFY muuttui)
    Q_PROPERTY(QString arkkitehtuuri READ arkkitehtuuri CONSTANT)

public:
    /** `juuri`: julkaisujen latausosoite (oletus GitHub). Testi antaa paikallisen osoitteen. */
    explicit Paivitys(QObject *parent = nullptr, const QString &juuri = QString(), const QString &kansio = QString())
        : QObject(parent), m_nam(new QNetworkAccessManager(this)) {
        m_juuri = juuri.isEmpty() ? QStringLiteral("https://github.com/nrahkko/deplex/releases/download") : juuri;
        m_kansio = kansio.isEmpty() ? QStandardPaths::writableLocation(QStandardPaths::DownloadLocation) : kansio;
    }

    QString tila() const { return m_tila; }
    double edistys() const { return m_edistys; }
    QString tiedosto() const { return m_tiedosto; }

    static QString arkkitehtuuri() {
#if defined(__aarch64__)
        return QStringLiteral("aarch64");
#elif defined(__arm__)
        return QStringLiteral("armv7hl");
#else
        return QString::fromLatin1(qgetenv("DEPLEX_PAIVITYS_ARCH")).isEmpty() ? QString() : QString::fromLatin1(qgetenv("DEPLEX_PAIVITYS_ARCH"));
#endif
    }

    static QString paketti(const QString &versio, const QString &arch) {
        return QStringLiteral("harbour-deplex-%1.%2.rpm").arg(versio, arch);
    }

    /** Lataa version `versio` (muotoa 1.2.3). Ei tee mitään, jos lataus on jo käynnissä. */
    Q_INVOKABLE void lataa(const QString &versio) {
        if (m_tila == "ladataan") return;
        const QString arch = arkkitehtuuri();
        if (!QRegExp(QStringLiteral("\\d{1,4}\\.\\d{1,4}\\.\\d{1,4}")).exactMatch(versio) || arch.isEmpty()) {
            aseta(QStringLiteral("virhe"), 0, QString());
            return;
        }
        m_versio = versio;
        aseta(QStringLiteral("ladataan"), 0, QString());
        QNetworkReply *r = m_nam->get(pyynto(QStringLiteral("%1/v%2/SHA256SUMS").arg(m_juuri, versio)));
        connect(r, &QNetworkReply::finished, this, [this, r, arch]() {
            r->deleteLater();
            const QByteArray runko = r->readAll().left(256 * 1024);
            if (r->error() != QNetworkReply::NoError) { aseta(QStringLiteral("virhe"), 0, QString()); return; }
            m_odotettu.clear();
            const QString nimi = paketti(m_versio, arch);
            for (const QByteArray &rivi : runko.split('\n')) {
                const QList<QByteArray> osat = rivi.simplified().split(' ');
                if (osat.size() == 2 && QString::fromLatin1(osat.at(1)).remove('*') == nimi && osat.at(0).size() == 64)
                    m_odotettu = osat.at(0).toLower();
            }
            if (m_odotettu.isEmpty()) { aseta(QStringLiteral("virhe"), 0, QString()); return; }
            hae(nimi);
        });
    }

    Q_INVOKABLE void unohda() { aseta(QString(), 0, QString()); }

signals:
    void muuttui();

private:
    QNetworkRequest pyynto(const QString &osoite) const {
        QNetworkRequest q{QUrl(osoite)};
        q.setAttribute(QNetworkRequest::FollowRedirectsAttribute, true);  // GitHub ohjaa tiedostot CDN:ään (https)
        q.setRawHeader("User-Agent", QByteArray("DeplexSailfish/") + DEPLEX_VERSIO);
        return q;
    }

    void hae(const QString &nimi) {
        QDir().mkpath(m_kansio);
        const QString kohde = m_kansio + "/" + nimi;
        auto *f = new QFile(kohde + QStringLiteral(".osa"), this);
        if (!f->open(QIODevice::WriteOnly | QIODevice::Truncate)) { delete f; aseta(QStringLiteral("virhe"), 0, QString()); return; }
        auto *h = new QCryptographicHash(QCryptographicHash::Sha256);
        QNetworkReply *r = m_nam->get(pyynto(QStringLiteral("%1/v%2/%3").arg(m_juuri, m_versio, nimi)));
        connect(r, &QNetworkReply::readyRead, this, [r, f, h]() {
            const QByteArray b = r->readAll();
            h->addData(b);
            f->write(b);
            if (f->size() > 300LL * 1024 * 1024) r->abort();  // sovelluspaketti on muutamia megatavuja
        });
        connect(r, &QNetworkReply::downloadProgress, this, [this](qint64 saatu, qint64 koko) {
            if (koko > 0) aseta(QStringLiteral("ladataan"), double(saatu) / double(koko), QString());
        });
        connect(r, &QNetworkReply::finished, this, [this, r, f, h, kohde]() {
            r->deleteLater();
            const QByteArray loput = r->readAll();
            h->addData(loput);
            f->write(loput);
            f->close();
            const bool ok = r->error() == QNetworkReply::NoError && h->result().toHex() == m_odotettu;
            delete h;
            if (!ok) {
                f->remove();
                f->deleteLater();
                aseta(QStringLiteral("virhe"), 0, QString());
                return;
            }
            QFile::remove(kohde);
            const bool siirretty = f->rename(kohde);
            f->deleteLater();
            if (!siirretty) { aseta(QStringLiteral("virhe"), 0, QString()); return; }
            aseta(QStringLiteral("valmis"), 1, QUrl::fromLocalFile(kohde).toString());
        });
    }

    void aseta(const QString &tila, double edistys, const QString &tiedosto) {
        m_tila = tila;
        m_edistys = edistys;
        m_tiedosto = tiedosto;
        emit muuttui();
    }

    QNetworkAccessManager *m_nam;
    QString m_juuri, m_kansio, m_versio, m_tila, m_tiedosto;
    QByteArray m_odotettu;
    double m_edistys = 0;
};
