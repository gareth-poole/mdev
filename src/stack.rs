use crate::{Result, Server};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Maria,
    MySql,
    Postgres,
    Sqlite,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Self::Maria => "mariadb",
            Self::MySql => "mysql",
            Self::Postgres => "postgres",
            Self::Sqlite => "sqlite",
        }
    }

    pub fn client(self, export: bool) -> &'static str {
        match (self, export) {
            (Self::Maria, false) => "mariadb --binary-mode -h127.0.0.1 -udb -pdb db",
            (Self::Maria, true) => {
                "mariadb-dump --single-transaction --quick -h127.0.0.1 -udb -pdb db"
            }
            (Self::MySql, false) => "mysql --binary-mode -h127.0.0.1 -udb -pdb db",
            (Self::MySql, true) => {
                "mysqldump --single-transaction --quick --no-tablespaces --set-gtid-purged=OFF -h127.0.0.1 -udb -pdb db"
            }
            (Self::Postgres, false) => {
                "PGPASSWORD=db psql -X -v ON_ERROR_STOP=1 -h127.0.0.1 -Udb db"
            }
            (Self::Postgres, true) => {
                "PGPASSWORD=db pg_dump --no-owner --no-privileges -h127.0.0.1 -Udb db"
            }
            (Self::Sqlite, false) => "sqlite3 -bail /home/dev/db.sqlite",
            (Self::Sqlite, true) => "sqlite3 -bail /home/dev/db.sqlite .dump",
        }
    }

    pub fn probe(self) -> &'static str {
        match self {
            Self::Maria => "mariadb -h127.0.0.1 -udb -pdb db -e 'SELECT 1'",
            Self::MySql => "mysql -h127.0.0.1 -udb -pdb db -e 'SELECT 1'",
            Self::Postgres => "PGPASSWORD=db psql -X -h127.0.0.1 -Udb db -c 'SELECT 1'",
            Self::Sqlite => "sqlite3 -readonly /home/dev/db.sqlite 'SELECT 1'",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub php: &'static str,
    pub engine: Engine,
    pub version: &'static str,
}

pub const DEFAULT: Stack = Stack {
    php: "8.4",
    engine: Engine::Maria,
    version: "11.8",
};

fn select(value: Option<&str>, versions: &[&'static str], key: &str) -> Result<&'static str> {
    let value = value.unwrap_or(versions[0]);
    versions
        .iter()
        .copied()
        .find(|&v| v == value)
        .ok_or_else(|| {
            format!(
                "Unsupported {key} version {value}. Choose {}",
                versions.join(", ")
            )
            .into()
        })
}

impl Stack {
    pub fn parse(php: Option<&str>, db: Option<&str>, version: Option<&str>) -> Result<Self> {
        let php = select(php, &["8.4", "8.3", "8.5"], "PHP")?;
        let (engine, versions): (Engine, &[&str]) = match db.unwrap_or("mariadb") {
            "mariadb" => (Engine::Maria, &["11.8", "10.11", "11.4", "12.3"]),
            "mysql" => (Engine::MySql, &["8.4", "8.0"]),
            "postgres" | "postgresql" | "pgsql" => (Engine::Postgres, &["17", "16", "18"]),
            "sqlite" => (Engine::Sqlite, &["3"]),
            other => return Err(format!("Unknown database type: {other}").into()),
        };
        Ok(Self {
            php,
            engine,
            version: select(version, versions, engine.name())?,
        })
    }

    pub fn key(self) -> String {
        format!("php{}-{}{}", self.php, self.engine.name(), self.version)
    }
    pub fn image(self, server: Server) -> String {
        if self == DEFAULT {
            server.image.into()
        } else {
            format!("{}-{}", server.image, self.key())
        }
    }
    pub fn yaml(self) -> String {
        format!(
            "php_version: \"{}\"\ndatabase:\n  type: {}\n  version: \"{}\"\n",
            self.php,
            self.engine.name(),
            self.version
        )
    }
}
