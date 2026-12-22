//! Values told by the place they stand in.
//!
//! `nas-atelier` is made of two ordinary words, and so is `circuit-breaker`.
//! What tells them apart is where they stand: the argument of `ssh`, the role
//! a `GRANT` names, the folder under `clients`, the account before `:x:1004:`.
//! Here the place is recognised first. The value only has to be more than the
//! words every company uses (`web`, `prod`, `postgres`).

use std::ops::Range;

use crate::compound::{is_public_model, worst, RESOURCE};
use crate::keys::is_shared_account;
use crate::names::TECHNOLOGY;
use crate::pattern::Regex;
use crate::plausible::is_uuid;
use crate::scan::{IDENTIFIER, NOT_SWEPT};
use crate::technical::{explain, is_coined, is_foreign, is_public_site, Piece};

pub(crate) const USER: &str = "SYSTEM_USER";

/// What a place holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Host,
    User,
    /// A name that an organisation gives to what it owns: a database, a
    /// namespace, a project, a folder of customers.
    Space,
    /// The same where names of software are as frequent: a container, a
    /// release, the label of a resource.
    Named,
    /// `host:path` or `user@host:path`.
    Remote,
    /// A branch: words of work, with the name of a customer among them.
    Branch,
}

/// What takes the arguments that follow the name of a command.
#[derive(Clone, Copy)]
enum Rest {
    None,
    /// One slot for each argument, the last one for all that follow.
    Each(&'static [Option<Slot>]),
    Last(Slot),
}

struct Command {
    names: &'static [&'static str],
    /// Options with an argument, and what it is when it matters.
    options: &'static [(&'static str, Option<Slot>)],
    rest: Rest,
}

use Slot::{Branch, Host, Named, Remote, Space, User};

#[rustfmt::skip]
const COMMANDS: &[Command] = &[
    Command { names: &["ssh", "mosh", "ssh-copy-id", "autossh"], options: &[("-l", Some(User)), ("-J", Some(Remote)), ("-i", None), ("-p", None), ("-o", None), ("-L", None), ("-R", None), ("-D", None), ("-F", None), ("-W", None), ("-M", None)], rest: Rest::Each(&[Some(Host), None]) },
    Command { names: &["scp", "rsync", "sftp"], options: &[("-i", None), ("-P", None), ("-e", None), ("-o", None), ("--exclude", None), ("-J", Some(Remote))], rest: Rest::Each(&[Some(Remote)]) },
    Command { names: &["ping", "ping6", "traceroute", "tracert", "mtr", "telnet", "nc", "ncat", "nslookup", "dig", "nmap", "Test-Connection", "Test-NetConnection", "Enter-PSSession", "mstsc", "wakeonlan", "etherwake", "ssh-keyscan", "arping", "snmpwalk"], options: &[("-c", None), ("-W", None), ("-w", None), ("-p", None), ("-t", None), ("-i", None), ("-ComputerName", Some(Host)), ("-Port", None), ("-v", None)], rest: Rest::Each(&[Some(Host), None]) },
    Command { names: &["psql", "pg_dump", "pg_restore", "pg_isready", "createdb", "dropdb", "pgbench", "vacuumdb", "pgcli", "pg_basebackup"], options: &[("-h", Some(Host)), ("--host", Some(Host)), ("-U", Some(User)), ("--username", Some(User)), ("-d", Some(Space)), ("--dbname", Some(Space)), ("-O", Some(User)), ("-p", None), ("-c", None), ("-f", None), ("-F", None), ("-t", None), ("-n", Some(Space)), ("-j", None), ("-D", None), ("-T", None)], rest: Rest::Each(&[Some(Space), Some(User)]) },
    Command { names: &["mysql", "mysqldump", "mariadb", "mariadb-dump", "mysqladmin", "mycli"], options: &[("-h", Some(Host)), ("--host", Some(Host)), ("-u", Some(User)), ("--user", Some(User)), ("-D", Some(Space)), ("-P", None), ("-e", None), ("-S", None)], rest: Rest::Each(&[Some(Space), None]) },
    Command { names: &["mongosh", "mongo", "mongodump", "mongorestore", "mongoexport", "redis-cli", "sqlcmd", "bcp", "sqlplus", "clickhouse-client", "influx"], options: &[("-h", Some(Host)), ("--host", Some(Host)), ("-S", Some(Host)), ("-U", Some(User)), ("-u", Some(User)), ("--username", Some(User)), ("-d", Some(Space)), ("--db", Some(Space)), ("-c", None), ("--collection", None), ("-p", None), ("-a", None), ("-P", None), ("-Q", None), ("-o", None)], rest: Rest::None },
    Command { names: &["kubectl", "oc", "helm", "stern", "k9s", "flux", "kubens", "kubectx", "velero", "istioctl", "kubeseal"], options: &[("-n", Some(Space)), ("--namespace", Some(Space)), ("--context", Some(Space)), ("--kube-context", Some(Space)), ("--cluster", Some(Space)), ("-c", None), ("--container", None), ("-f", None), ("--from", Some(Named)), ("-o", None), ("-l", None), ("--tail", None), ("--set", None), ("--version", None)], rest: Rest::None },
    Command { names: &["useradd", "adduser", "usermod", "userdel", "deluser", "passwd", "chage", "finger", "smbpasswd", "id", "su", "loginctl", "pdbedit", "kinit", "gpasswd", "chsh", "lslogins"], options: &[("-G", None), ("-g", None), ("-aG", None), ("-s", None), ("-d", None), ("-c", None), ("-e", None), ("-p", None), ("-M", None), ("-E", None), ("-a", Some(User)), ("-u", Some(User)), ("-l", None), ("--shell", None), ("--home", None), ("--groups", None)], rest: Rest::Last(User) },
    Command { names: &["crontab", "pkill", "killall", "systemd-run", "runuser", "lsof"], options: &[("-u", Some(User)), ("-U", Some(User))], rest: Rest::None },
    Command { names: &["virsh", "lxc-attach", "pct", "vagrant", "multipass", "VBoxManage", "incus", "machinectl"], options: &[("-n", Some(Host))], rest: Rest::Each(&[None, Some(Named)]) },
    Command { names: &["ansible"], options: &[("-i", None), ("-m", None), ("-a", None), ("-u", Some(User)), ("-l", Some(Named))], rest: Rest::Each(&[Some(Named), None]) },
    Command { names: &["ansible-playbook"], options: &[("-l", Some(Named)), ("--limit", Some(Named)), ("-u", Some(User)), ("-i", None), ("-e", None)], rest: Rest::None },
    Command { names: &["aws", "gcloud", "az", "doctl", "scw", "wrangler", "vercel", "firebase", "heroku", "flyctl", "fly", "gsutil", "bq"], options: &[("--profile", Some(Space)), ("--project", Some(Space)), ("--resource-group", Some(Space)), ("-g", Some(Space)), ("--cluster", Some(Space)), ("--cluster-name", Some(Space)), ("--bucket", Some(Space)), ("--function-name", Some(Named)), ("--db-instance-identifier", Some(Space)), ("--app", Some(Space)), ("-a", Some(Space)), ("--account-name", Some(Space)), ("--vault-name", Some(Space)), ("--log-group-name", None), ("--name", Some(Named)), ("-n", Some(Named)), ("--secret-id", Some(Named)), ("--instance", Some(Space))], rest: Rest::None },
];

/// Words after the name of a command that announce one more argument.
#[rustfmt::skip]
const SUBCOMMANDS: &[(&str, Slot)] = &[
    (r"(?:kubectl|oc)(?: -\S+(?: \S+)?)*? (?:get|describe|delete|create|edit|label|annotate|patch) (?:ns|namespaces?|projects?) ", Space),
    (r"(?:kubectl|oc) config (?:use|set|delete|rename)-context ", Space),
    (r"(?:kubens|kubectx|kubectl ns|kubectl ctx|oc project|oc new-project|docker context (?:use|create|inspect|rm)|gcloud config set project|terraform workspace (?:select|new|delete)|tofu workspace (?:select|new)|pulumi stack (?:select|init)|vault (?:login|namespace lookup)|heroku (?:apps:info|git:remote -a)|doctl kubernetes cluster kubeconfig save|az account set --subscription|fly deploy -a|dokku (?:apps:create|config|logs|ps:restart)) ", Space),
    (r"argocd (?:app|proj|cluster) (?:get|sync|diff|delete|history|rollback|wait|logs|set|create) ", Space),
    (r"flux (?:reconcile|get|suspend|resume|logs) (?:kustomization|ks|helmrelease|hr|source git) ", Named),
    (r"(?:kubectl|oc)(?: -\S+ \S+)*? (?:logs|exec|describe|get|delete|scale|edit|port-forward|rollout (?:status|restart|undo|history)|cp|top)(?: -{1,2}[a-z]+)* (?:(?:pods?|po|deploy(?:ments?)?|svc|services?|sts|statefulsets?|jobs?|cronjobs?|cm|configmaps?|secrets?|ing|ingress(?:es)?|pvc|ds|daemonsets?|node|nodes?|hpa|certificates?|helmrelease|application)[/ ])?", Named),
    (r"helm (?:get \w+|upgrade|install|uninstall|status|history|rollback|diff upgrade|test|template)(?: -{1,2}[\w-]+)* ", Space),
    (r"docker (?:exec|logs|stop|start|restart|rm|inspect|kill|attach|top|stats|port)(?: -{1,2}[\w-]+)* ", Named),
    (r"docker(?:-| )compose (?:-p|--project-name) ", Space),
    (r"(?:systemctl|journalctl)(?: --user)?(?: \w+)?(?: -u)? ", Named),
    (r"git (?:checkout|switch|merge|rebase|branch|worktree add|cherry|push|pull)(?: -{1,2}[\w-]+)*(?: (?:origin|upstream))? ", Branch),
    (r"git (?:log|shortlog)[^\n|;]*? --(?:author|committer)[= ][\x22']?", User),
    (r"(?:chown|chgrp|install -o)(?: -{1,2}[\w-]+)* ", User),
    (r"(?:sudo|doas)(?: -\w+)*? -u ", User),
    (r"(?:ssh-keygen|ssh)[^\n|;]*? -C [\x22']?", User),
    (r"net user ", User),
    (r"net use (?:\w: )?\\\\", Host),
    (r"(?:mount(?:\.cifs)?(?: -\S+ \S+)*|smbclient(?: -\S+ \S+)*) //", Host),
    (r"(?:createuser|dropuser)(?: -{1,2}[\w-]+)* ", User),
];

/// Keys of lists of accounts, of machines, and of what an organisation names.
const LISTS: &str = r"(?i)(?:^|[^\p{L}\p{N}])[\x22']?(?:((?:[a-z]+_)?(?:admins?|administrators|owners?|users|usernames|members|reviewers|maintainers|approvers|operators|sudoers|assignees|accounts|logins|subscribers|codeowners|utilisateurs|membres|administrateurs))|((?:[a-z]+_)?(?:hosts|servers|nodes|machines|targets|allowed_hosts|brokers|replicas|serveurs|hostnames|peers|members_nodes|upstreams))|((?:[a-z]+_)?(?:namespaces|databases|schemas|tenants|clients|customers|buckets|workspaces|projects|sites|stores|brands|clusters)))[\x22']?[ ]{0,20}[:=][ ]{0,3}(?:\[\s*|\n[ ]*-[ ]+)";

/// Other places, where `v` is the value.
#[rustfmt::skip]
const PLACES: &[(&str, Slot, bool)] = &[
    // /etc/passwd, /etc/shadow
    // `~/.pgpass`: host, port, database, account, password.
    (r"(?m)^[\w.-]+:(?:\d+|\*):(?P<v>[a-z_][\w.-]{1,}):[\w.-]+:", Space, true),
    (r"(?m)^[\w.-]+:(?:\d+|\*):[\w.*-]+:(?P<v>[a-z_][\w.-]{1,}):", User, true),
    (r"(?m)^(?P<v>[a-z_][\w.-]{1,}):[x!*]?:\d+:(?:\d+|\d*:\d*):", User, true),
    (r"(?m)^(?P<v>[a-z_][\w.-]{1,}):(?:\$\d\w?\$|!|\*):?\S*:\d{5}:", User, true),
    // last, who, w, ps aux, ls -l
    (r"(?m)^(?P<v>[a-z_][\w.-]{1,})[ \t]+(?:pts/\d+|tty\w+|:\d)[ \t]", User, true),
    (r"(?m)^[ \t]*(?P<v>[a-z_][\w.-]{1,})\+?[ ]+\d{1,8}[ ]+\d{1,3}\.\d[ ]+\d{1,3}\.\d[ ]", User, true),
    (r"(?m)^[dl-][rwxsStT-]{9}[.+@]?[ ]+\d+[ ]+(?P<v>[A-Za-z_][\w.-]{1,})[ ]", User, true),
    (r"(?m)^[dl-][rwxsStT-]{9}[.+@]?[ ]+\d+[ ]+\S+[ ]+(?P<v>[A-Za-z_][\w.-]{1,})[ ]+[\d.,]+[KMG]?[ ]", User, true),
    // uid=1021(ada) gid=1021(ada) groups=...
    (r"(?-u:\b)(?:[ug]id|groups)=(?:\d+(?:\([\w.-]+\))?,)*\d+\((?P<v>[\w.-]{2,})\)", User, true),
    // SQL
    (r"(?i)(?-u:\b)(?:grant|revoke)[ \t][^;\n]{2,160}?[ \t](?:to|from)[ \t]+[\x22'`]?(?P<v>[a-z_][\w.-]{1,})[\x22'`]?[ \t]*(?:;|,|@|$|with|cascade)", User, true),
    (r"(?i)(?-u:\b)(?:create|alter|drop)[ \t]+(?:role|user|login)[ \t]+(?:if (?:not )?exists[ \t]+)?[\x22'`\[]?(?P<v>[a-z_][\w.-]{1,})", User, true),
    (r"(?i)(?-u:\b)(?:owner to|set role|set session authorization|authorization|owned by)[ \t]+[\x22'`]?(?P<v>[a-z_][\w.-]{1,})", User, true),
    (r"(?i)(?-u:\b)(?:create|alter|drop|on|comment on)[ \t]+(?:database|schema|tablespace)[ \t]+(?:if (?:not )?exists[ \t]+)?[\x22'`\[]?(?P<v>[a-z_][\w.-]{1,})", Space, true),
    (r"(?:^|[\n;])[ \t]*(?:USE|use|\\c|\\connect)[ \t]+[\x22'`\[]?(?P<v>[A-Za-z_][\w-]{2,})[\x22'`\]]?[ \t]*(?:;|\n|$)", Space, true),
    // ~/.ssh/config, haproxy, /etc/hosts, inventories, nmap
    (r"(?m)^[ \t]*(?:Host|HostName|ProxyJump)[ \t]+(?:[\w.-]*[*?][.-]?)?(?P<v>[A-Za-z0-9][\w.-]{2,})[ \t]*$", Host, true),
    (r"(?m)^[ \t]*server[ \t]+(?P<v>[A-Za-z0-9][\w.-]{2,})[ \t]+[\w.-]+:\d+", Host, true),
    (r"(?m)^[ \t]*(?:backend|frontend|upstream|listen|use_backend|default_backend)[ \t]+(?P<v>[A-Za-z0-9][\w.-]{2,})[ \t]*\{?[ \t]*$", Named, true),
    (r"(?m)^[ \t]*(?:\d{1,3}\.){3}\d{1,3}[ \t]+(?P<v>[A-Za-z][\w.-]{2,})(?:[ \t]+[A-Za-z][\w.-]*)*[ \t]*(?:#|$)", Host, true),
    (r"(?m)^[ \t]*(?:\d{1,3}\.){3}\d{1,3}[ \t]+[A-Za-z][\w.-]{2,}[ \t]+(?P<v>[A-Za-z][\w.-]{2,})[ \t]*(?:#|$)", Host, true),
    (r"(?m)^(?P<v>[A-Za-z][\w.-]{2,})[ \t]+(?:ansible_|[\w.]+=\S+[ \t]+ansible_)", Host, true),
    (r"scan report for (?P<v>[A-Za-z][\w.-]{2,})", Host, true),
    // bk_pressing-royal/web2, databaseName=x, the database is x, connected to x as y
    (r"(?-u:\b)(?:bk|bck|be|fe|backend|frontend|pool|vip)_(?P<v>[A-Za-z][\w.-]{2,})", Named, true),
    (r"(?i)(?:^|[;\x22'\s])(?:databaseName|initial catalog|databases?|dbname|db|schema|search_path|currentSchema|serviceName|service_name|replicaSet|authSource)[ ]?=[ ]?[\x22']?(?P<v>[a-z][\w.-]{2,})(?:[;\x22'\s&]|$)", Space, true),
    (r"(?i)(?:^|[;\x22'\s])(?:server|data source|addr|address|network address|host|hostname|failover partner)[ ]?=[ ]?(?:tcp:)?[\x22']?(?P<v>[a-z][\w-]{2,})(?:[;\x22'\s,:\\]|$)", Host, true),
    (r"(?:thin:|(?:sqlplus|sqlldr|expdp|impdp|rman)(?:\.exe)? (?:-\w+ )*[\x22']?)(?P<v>[A-Za-z][\w.-]{2,})/[^\s@/]{3,60}@", User, true),
    (r"(?i)(?-u:\b)(?:database|base(?: de donn[ée]es)?|bdd|db|schema|sch[ée]ma|bucket|namespace|cluster|tenant|index|topic|queue|volume|server|serveur|host|machine|vm|nas|datenbank)(?: name)? (?:is|est|s'appelle|is called|is named|named|called|nomm[ée]e?|appel[ée]e?|hei(?:ß|ss)t)[ ][`\x22']?(?P<v>[a-z][\w.-]{2,})", Space, false),
    (r"(?i)(?-u:\b)(?:connected|connecting|connection|logged in|logging in|log in|signed in|authenticated|running|login|connect[ée]e?|ssh(?: in)?|deploys?|deployed|d[ée]ploy[ée]e?|runs)(?-u:\b)[^\n]{0,60}? (?:as|en tant que|avec le compte|als|with user|under) (?:user |the |l'utilisateur )?[\x22'`]?(?P<v>[a-z][\w.-]{2,})(?-u:\b)", User, true),
    (r"(?i)(?:connected|connecting|connection|switched|connect[ée]e?)(?-u:\b)[^\n]{0,24}? to (?:the )?(?:db|database|schema|server|host|cluster|tenant|namespace|bucket) [\x22'`]?(?P<v>[a-z][\w.-]{2,})", Space, true),
    // jvisser: { pin: ... }, jvisser:\n    role: admin
    (r"(?m)(?:^|[{,])[ \t]*[\x22']?(?P<v>[a-z][\w.-]{2,})[\x22']?:[ ]*\{?\s*[\x22']?(?:pin|password|passwd|pass|pwd|role|roles|email|mail|phone|badge|uid|full_?name|display_?name|shell|sudo|pubkey|ssh_keys?|authorized_keys|password_hash)[\x22']?[ ]*:", User, false),
    // POSTGRES_DB=x, container_name: x, namespace="x", author: x, where login = 'x'
    (r"(?-u:\b)(?:[A-Z][A-Z0-9]*_)*(?:DB|DATABASE|DBNAME|SCHEMA|BUCKET|NAMESPACE|TENANT|CLUSTER|PROJECT|WORKSPACE|VAULT|CONTAINER|STACK|CUSTOMER|CLIENT)(?:_NAME|_ID|_SLUG|_CODE)?[ ]?[=:][ ]?[\x22']?(?P<v>[A-Za-z][\w.-]{2,})(?:[\x22'\s,;)]|$)", Space, true),
    (r"(?-u:\b)(?:[A-Z][A-Z0-9]*_)*(?:HOST|HOSTNAME|SERVER|NODE|MACHINE|ENDPOINT|PEER|BROKER|MASTER|REPLICA)(?:_NAME)?[ ]?[=:][ ]?[\x22']?(?P<v>[A-Za-z][\w-]{2,})(?:[\x22'\s,;):]|$)", Host, true),
    (r"(?:^|[\s\x22'{,;(&?])(?:container_name|namespace|bucket(?:_?[nN]ame)?|database(?:_?[nN]ame)?|db_?[nN]ame|cluster(?:_?[nN]ame|_id)?|tenant(?:_?[iI]d|_?[sS]lug|_?[nN]ame)?|project(?:_?[iI]d|_?[sS]lug)|workspace|releaseName|serviceAccountName|secretName|claimName|configMapName|account_?[nN]ame|customer(?:_?[sS]lug|_?[iI]d)?|client_?[sS]lug|org(?:_?[sS]lug)?|shop|store|slug|realm|schema_?[nN]ame|index_?[nN]ame|credentials_?[iI]d|key_?[nN]ame|secretRef|secret_?[iI]d|queue_?[nN]ame|topic_?[nN]ame|stack_?[nN]ame|resource_?[gG]roup(?:_?[nN]ame)?|vault_?[nN]ame)\\?[\x22']?[ ]{0,10}[=:][ ]{0,3}\\?[\x22']?(?P<v>[A-Za-z][\w.-]{2,})(?:[\x22'\\\s,;)}&]|$)", Space, true),
    (r"(?:^|[\s\x22'{,;(&?])(?:host|hostname|host_?[nN]ame|node(?:_?[nN]ame)?|machine(?:_?[nN]ame)?|server(?:_?[nN]ame)?|instance(?:_?[nN]ame|_id)?|computer(?:_?[nN]ame)?|device(?:_?[nN]ame)?|agent(?:_?[nN]ame)?|src_host|dst_host|workstation|station|till|terminal|peer|replica|primary|bastion)\\?[\x22']?[ ]{0,10}[=:][ ]{0,3}\\?[\x22'](?P<v>[A-Za-z][\w.-]{2,})\\?[\x22']", Host, true),
    (r"(?:^|[\s\x22'{,;(&?])(?:[a-z]+_)?(?:author|owner|assignee|reviewer|approver|operator|actor|principal|login|user|user_?[nN]ame|uid|created_?[bB]y|updated_?[bB]y|requested_?[bB]y|deleted_?[bB]y|approved_?[bB]y|assigned_?[tT]o|run_?[bB]y|triggered_?[bB]y|modified_?[bB]y|signed_?[bB]y|on_?call|committer|maintainer|submitter|initiator|impersonated_?[uU]ser)\\?[\x22']?[ ]{0,10}[=:][ ]{0,3}\\?[\x22']?@?(?P<v>[a-z][\w.-]{2,})(?:[\x22'\\\s,;)}&]|$)", User, true),
    (r"(?i)(?-u:\b)(?:where|and|or|set|on|,)[ ]+(?:\w+\.)?(?:login|user_?name|account|owner|author|created_by|updated_by|assignee|operator|uid|agent)[ ]*(?:=|<>|!=|like|in[ ]*\()[ ]*'(?P<v>[a-z][\w.-]{2,})%?'", User, true),
    (r"(?i)(?-u:\b)(?:where|and|or|set|on|,)[ ]+(?:\w+\.)?(?:host|hostname|server|machine|node|tenant|tenant_id|tenant_slug|slug|client_slug|customer_slug|datname|schemaname|table_schema|database|bucket|site_code|workspace)[ ]*(?:=|<>|!=|like|in[ ]*\()[ ]*'(?P<v>[a-z][\w.-]{2,})%?'", Space, true),
    // --station GVA-3, --tenant=x
    (r"[ ]--(?:host|hostname|station|site|node|terminal|store|shop|device|machine|agent|server|remote|peer)[ =][\x22']?(?P<v>[A-Za-z][\w.-]{2,})(?:[\x22'\s]|$)", Host, true),
    (r"[ ]--(?:tenant|client|customer|project|org|organization|bucket|namespace|cluster|database|db|schema|workspace|account)[ =][\x22']?(?P<v>[A-Za-z][\w.-]{2,})(?:[\x22'\s]|$)", Space, true),
    // terminal=caisse2-lune, VM 104 (x), /dav/files/x/, the account X is locked
    (r"(?:^|[\s,;])(?:terminal|station|workstation|till|caisse|poste|host|hostname|node|server|machine|pos|device)=(?P<v>[A-Za-z][\w.-]{2,})(?:[\s,;]|$)", Host, true),
    (r"(?-u:\b)(?:VM|CT|LXC|VMID|vm|ct|container|instance)[ ]#?\d{2,6}[ ]\((?P<v>[A-Za-z][\w.-]{2,})\)", Host, true),
    (r"/(?:dav/files|dav/calendars|dav/addressbooks|caldav|u|~)/(?P<v>[A-Za-z][\w.-]{2,})/", User, true),
    (r"(?-u:\b)(?:[Aa]ccount|[Uu]ser|[Ll]ogin|[Cc]ompte|[Uu]tilisateur|[Ss]chema|[Ss]ch[ée]ma)s?[ ]?:?[ ](?P<v>[A-Z][A-Z0-9]*_[A-Z0-9_]{2,40})(?-u:\b)", User, true),
    // server at "x", user "y"
    (r"(?i)(?-u:\b)(?:server|host|machine|serveur|h[ôo]te|node) (?:at|on|named|nomm[ée]e?)?[ ]?\\?[\x22'`](?P<v>[A-Za-z][\w.-]{2,})\\?[\x22'`]", Host, true),
    (r"(?i)(?-u:\b)(?:user|role|login|account|principal|utilisateur|r[ôo]le|compte|usuario|benutzer)(?: name)?[ ]\\?[\x22'](?P<v>[A-Za-z][\w.-]{2,})\\?[\x22']", User, true),
    (r"(?i)(?-u:\b)(?:database|schema|bucket|tenant|workspace|tablespace|base(?: de donn[ée]es)?|sch[ée]ma)(?: name)?[ ]\\?[\x22'](?P<v>[A-Za-z][\w.-]{2,})\\?[\x22']", Space, true),
    (r"(?:^|[\s\x22'`(,|\\:])(?P<v>svc[_-][A-Za-z0-9][\w-]{2,})(?:[\s\x22'`),|:@]|$)", User, true),
    // the owner of a branch at a forge
    (r"(?:^|\s)(?P<v>[a-z][\w-]{2,}):(?:feat|fix|feature|hotfix|bugfix|chore|docs|refactor|patch|release|main|master|dev)(?:[/\s-]|$)", User, true),
    // zones, dhcp, syslog, cron, sudoers, units, ansible
    (r"(?m)^(?P<v>[A-Za-z][\w-]{2,})[ \t]+(?:\d+[ \t]+)?IN[ \t]+(?:A|AAAA|CNAME|TXT|SRV|MX)[ \t]", Host, true),
    (r"(?m)(?:^[ \t]*host|option host-name)[ ]+[\x22']?(?P<v>[A-Za-z][\w-]{2,})[\x22']?[ ]*[{;]", Host, true),
    (r"(?m)^(?:<\d+>\d? ?)?(?:[A-Z][a-z]{2}[ ]+\d{1,2} \d\d:\d\d:\d\d|\d{4}-\d\d-\d\dT[\d:.]+(?:Z|[+-]\d\d:?\d\d)) (?P<v>[A-Za-z][\w.-]{2,}) [\w./@-]+(?:\[\d+\])?:", Host, true),
    (r"(?m)^(?:@\w+|(?:[\d*/,-]+[ \t]+){5})(?P<v>[a-z_][\w.-]{2,})[ \t]+/", User, true),
    (r"(?m)^(?P<v>[a-z_][\w.-]{2,})[ \t]+ALL[ ]?=", User, true),
    (r"(?m)^(?:User|Group|Owner|RunAs)=(?P<v>[a-z_][\w.-]{2,})[ \t]*$", User, true),
    (r"(?m)^(?:ok|changed|fatal|failed|skipping|unreachable): \[(?P<v>[A-Za-z][\w.-]{2,})", Host, true),
    (r"(?m)^(?P<v>[A-Za-z][\w.-]{2,})[ ]+: ok=\d", Host, true),
    // ping: x: Name or service not known, connect to host x port 22
    (r"(?:ping|ssh|curl|getaddrinfo \w+|lookup|resolve host(?:name)?|connect to host|connect to|could not resolve(?: host)?|no route to|resolving)[: ]{1,2}[\x22']?(?P<v>[a-z][\w.-]{2,})[\x22']?(?::| port | on \d|: (?:Name|No|Temporary|no such))", Host, true),
    // instance="x:9100", targets: ['x:9100'], tcp(x:3306), @x:5432/
    (r"[\x22'(@](?P<v>[A-Za-z][\w-]{2,}):\d{2,5}(?:[\x22')/]|$)", Host, true),
    (r"(?i)(?:jdbc:\w+|rediss?|https?|ldaps?|amqps?|mqtts?|nats|ssh|s?ftp|smb|cifs|nfs|tcp|udp|clickhouse|memcached|kafka|bolt|neo4j|opc\.tcp|rtsp)(?::thin)?:(?:@)?//(?:[^\s/@\x22']{1,80}@)?(?P<v>[A-Za-z][\w-]{2,})(?:[:/;\x22'\s?]|$)", Host, true),
    (r"(?i)(?:jdbc:oracle:thin:[^\s@]*@(?://)?)[\w.-]+:\d+[:/](?P<v>\w[\w.-]{2,})", Space, true),
    (r"://(?P<v>[A-Za-z][\w.-]{2,}):[^\s/@:]{1,100}@", User, true),
    (r"://(?P<v>[A-Za-z][\w.-]{2,})@[\w.-]+", User, true),
    // who did what, in a journal or at a forge
    (r"(?-u:\b)(?:started|created|triggered|approved|requested|pushed|merged|run|launched|deployed|owned|modified|updated|reported|locked|opened|closed|assigned|reviewed|executed|submitted|signed|changed|edited|uploaded|deleted|invoked|performed|initiated|acquired|held) (?:by|to) (?:user )?[\x22'`@]?(?P<v>[a-z][\w.-]{2,})(?-u:\b)", User, false),
    (r"(?m)(?:^|[\])\dZ>][:,]? )(?P<v>[a-z][\w.-]{2,}) (?:pushed|started|created|triggered|approved|requested|merged|launched|deployed|modified|updated|reported|locked|unlocked|opened|closed|assigned|joined|left|logged|connected|disconnected|uploaded|deleted|commented|rebooted|restarted|signed)(?-u:\b)", User, false),
    // git log --format, git blame, reviewers
    (r"(?m)(?:^[*|/\\ ]*\^?[0-9a-f]{7,40} [^\n]*?\((?:[^()\n]*, )?)(?P<v>[a-z][a-z0-9._-]{2,38})(?:[,)]|[ ]+\d{4}-\d\d-\d\d)", User, false),
    // the machines: `x` (prod), `y` (backup)
    (r"(?i)(?:machines?|serveurs?|servers?|hosts?|h[ôo]tes?|n[oœ]euds?|nodes?|servidor(?:es)?|rechner|vms?|nas|bastion|base de donn[ée]es|databases?|namespace|bucket|cluster)(?-u:\b)[^`\n]{0,40}`(?P<v>[a-z][\w.-]{2,})`", Host, true),
    (r"(?i)(?:machines|serveurs|servers|hosts|h[ôo]tes|n[oœ]uds|nodes|servidores|vms|databases)(?-u:\b)[^`\n]{0,40}`[^`\n]+`[^`\n]{0,40}`(?P<v>[a-z][\w.-]{2,})`", Host, true),
    (r"(?i)(?:comptes?|accounts?|login|utilisateurs?|users?|identifiants?|konto|cuenta|utente)(?-u:\b)(?:[^`\n-][^`\n]{0,39})?`(?P<v>[a-z][\w.-]{2,})`", User, true),
    // branches
    (r"(?:HEAD -> |[Mm]erge (?:remote-tracking )?branch '(?:origin/)?|[Bb]ranch(?:e)?: |On branch |Switched to (?:a new )?branch '|Source: |Target: |refs/heads/|origin/|tree/)(?P<v>[A-Za-z][\w./-]{3,})", Branch, false),
    (r"(?m)^[* ] (?P<v>[a-z][\w./-]{3,})[ \t]*$", Branch, false),
    (r"(?-u:\b)(?P<v>(?:feature|feat|fix|hotfix|bugfix|release|wip|support|client|customer|projet|project|task|story)/[\w.-]{3,})", Branch, false),
    // resource "aws_instance" "x", module "x", module.x.
    (r#"(?-u:\b)(?:resource|data)[ \t]+"\w+"[ \t]+"(?P<v>[\w-]{3,})""#, Named, true),
    (r#"(?-u:\b)module[ \t]+"(?P<v>[\w-]{3,})""#, Named, true),
    (r"(?-u:\b)module\.(?P<v>[a-z][\w-]{2,})(?:[.\[]|$)", Named, true),
    (r"(?-u:\b)(?:aws|google|azurerm|kubernetes|helm|ovh|scaleway|hcloud|digitalocean|cloudflare|openstack|vsphere|proxmox)_\w+\.(?P<v>[a-z][\w-]{2,})(?:[.\[\s]|$)", Named, true),
    (r"(?m)^kind:[ ]*Namespace[ ]*\nmetadata:[ ]*\n(?:[ ]+labels:[^\n]*\n)?[ ]+name:[ ]*[\x22']?(?P<v>[\w-]{3,})", Space, true),
    (r"(?i)(?:in(?: the)? namespace|namespace|deployments?\.apps|pods?|services?|secrets?|configmaps?|volume|persistentvolumeclaims?|ingress(?:es)?|jobs?\.batch|statefulsets?\.apps|daemonsets?\.apps|nodes?)[ ]\\?[\x22'](?P<v>[a-z0-9][\w.-]{3,})\\?[\x22']", Named, true),
    // CHILD_SA x{4}
    (r"(?:CHILD_SA|IKE_SA) (?P<v>[A-Za-z][\w-]{2,})[\[{]", Named, true),
    // a role, a user and a tenant in the resources of a cloud
    (r"arn:aws[\w-]*:iam::\d*:(?:user|role|group|instance-profile)/(?:[\w-]+/)*(?P<v>[\w+=,.@-]{3,})", User, true),
    (r"arn:aws[\w-]*:[\w-]+:[\w-]*:\d*:(?:(?:function|table|cluster|db|secret|log-group|stack|project|key|topic|queue|task-definition|service)[:/])?(?P<v>[A-Za-z][\w.-]{3,})", Space, true),
    (r"(?i)(?-u:\b)(?:DC|OU|CN)=(?P<v>[A-Za-z][\w.-]{2,})(?:[,/\x22'\s>;]|$)", Space, true),
    (r"(?:^|[\s\x22'(,])SIP/(?P<v>[A-Za-z][\w.-]{2,})", Named, true),
];

/// A machine, an account or a folder that a documentation invents.
#[rustfmt::skip]
const INVENTED: &[&str] = &[
    "example", "examples", "sample", "placeholder", "dummy", "foo", "bar", "baz", "qux", "foobar", "acme", "hostname", "servername", "username", "yourname",
    "something", "whatever", "default", "main", "master", "origin", "upstream", "head", "develop", "development", "trunk", "nobody", "everyone", "anonymous",
    "localhost", "kubernetes", "minikube", "docker-desktop", "staging", "production", "preprod", "remote", "local", "none", "null", "true", "false",
    "this", "self", "all", "any", "public", "private", "global", "internal", "external", "temp", "tmp", "simple", "basic", "current", "existing",
    "instance", "server", "target", "source", "destination", "machine", "database", "namespace", "cluster", "project", "bucket", "folder",
    "information_schema", "pg_catalog", "performance_schema", "template0", "template1",
];

/// What follows "my" in the name of an example.
const SITES: &[&str] = &[
    "site", "host", "user", "domain", "company", "org", "name", "db", "app", "repo", "registry",
];

/// Whether a name was made up for an explanation: `my-app`, `your-bucket`.
fn is_invented(value: &str) -> bool {
    let lower = value.to_lowercase();
    INVENTED.contains(&lower.as_str())
        || [
            "my-", "my_", "your-", "your_", "example-", "example_", "test-", "test_", "demo-",
            "some-", "mon-", "votre-", "foo-", "acme-",
        ]
        .iter()
        .any(|head| {
            lower.starts_with(head)
                && (matches!(
                    *head,
                    "your-" | "your_" | "votre-" | "example-" | "example_"
                ) || worst(&lower[head.len()..]) <= Piece::Software)
        })
        // `myserver`, `yourcompany`
        || ["my", "your"].iter().any(|head| {
            lower
                .strip_prefix(head)
                .is_some_and(|rest| INVENTED.contains(&rest) || SITES.contains(&rest))
        })
        || lower.split(['-', '_', '.']).any(|part| {
            matches!(
                part,
                "example" | "sample" | "placeholder" | "yourdomain" | "xxx"
            )
        })
}

/// Whether the value of a place is somebody's, and how sure that is. `sure`
/// says that the place leaves no doubt, as after the prompt of a terminal.
/// Longer values are data. The expressions leave it out: a bound on a class of
/// characters costs a copy of the class for each length.
const LONGEST: usize = 80;

pub(crate) fn fits(slot: Slot, value: &str, sure: bool) -> Option<(&'static str, f32)> {
    let letters = value.chars().filter(|c| c.is_alphabetic()).count();
    let plain = value
        .chars()
        .all(|c| c.is_alphanumeric() || "._-/".contains(c));
    if letters < 3 || !plain || value.len() > LONGEST || is_uuid(value) || is_invented(value) {
        return None;
    }
    let composed = value.contains(['-', '_', '.']) || value.contains(|c: char| c.is_ascii_digit());
    let worst = worst(value);
    let score = if sure && (composed || worst >= Piece::Unknown) {
        IDENTIFIER
    } else {
        NOT_SWEPT
    };
    match slot {
        Slot::User => {
            let lower = value.to_lowercase();
            let known = is_shared_account(value)
                || TECHNOLOGY.contains(&lower.as_str())
                || value.contains('/');
            // Past the accounts that every machine has, an account in a sure
            // place is somebody's or some team's, even made of words: `backup_ops`.
            let joined = value == lower
                && value.contains(['_', '-'])
                && value.split(['_', '-']).all(|part| part.len() >= 2);
            let named = is_for_a_service(&lower)
                || worst >= Piece::Word
                || sure && (joined || is_coined(value));
            (!known && named && (sure || worst >= Piece::Unknown)).then_some((USER, score))
        }
        Slot::Host | Slot::Space => {
            // "MongoDB" is a program, "SOA" the record of a zone.
            let program = !composed && explain(&value.to_lowercase()) <= Piece::Software;
            let acronym = value.len() <= 4 && value.chars().all(|c| c.is_ascii_uppercase());
            if program || acronym || is_public_host(value) || is_public_model(value) {
                return None;
            }
            let chosen = worst >= Piece::Word && (sure || composed || worst >= Piece::Unknown);
            chosen.then_some((RESOURCE, score))
        }
        Slot::Named => (is_foreign(value) && !is_public_host(value) && !is_public_model(value))
            .then_some((RESOURCE, NOT_SWEPT)),
        Slot::Remote | Slot::Branch => None,
    }
}

/// `svc_paie`: what the account is for says whose it is.
fn is_for_a_service(account: &str) -> bool {
    [
        "svc", "sa", "srv", "usr", "ext", "adm", "dba", "etl", "app", "batch",
    ]
    .iter()
    .any(|head| {
        account
            .strip_prefix(head)
            .is_some_and(|rest| rest.starts_with(['_', '-', '.']))
    })
}

fn is_public_host(value: &str) -> bool {
    let labels = value.rsplit('.').take(2).map(str::len).sum::<usize>() + 1;
    value.contains('.')
        && (crate::hosts::is_public(value)
            || is_public_site(&value[value.len().saturating_sub(labels)..].to_lowercase()))
}

pub(crate) struct Slots {
    commands: Regex,
    subcommands: Vec<(Regex, Slot)>,
    places: Vec<(Regex, usize, Slot, bool)>,
    lists: Regex,
    item: Regex,
    section: Regex,
    windows: Regex,
    announced: Regex,
    unix: Regex,
}

type Found<'f> = &'f mut dyn FnMut(Range<usize>, &'static str, f32);

impl Slots {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        let names: Vec<&str> = COMMANDS
            .iter()
            .flat_map(|c| c.names.iter().copied())
            .collect();
        Ok(Self {
            commands: Regex::new(&format!(r"(?-u:\b)(?:{})(?:\.exe)?[ ]", names.join("|")))?,
            subcommands: SUBCOMMANDS
                .iter()
                .map(|(pattern, slot)| Ok((Regex::new(&format!(r"(?-u:\b){pattern}"))?, *slot)))
                .collect::<Result<_, crate::pattern::Error>>()?,
            places: PLACES
                .iter()
                .map(|(pattern, slot, sure)| {
                    let regex = Regex::new(pattern)?;
                    let group = regex.group("v").unwrap_or(0);
                    Ok((regex, group, *slot, *sure))
                })
                .collect::<Result<_, crate::pattern::Error>>()?,
            lists: Regex::new(LISTS)?,
            item: Regex::new(
                r#"^\s*(?:[-,]\s+|,\s*)?["']?([A-Za-z][\w.:@-]{1,})["']?\s*(?:[,\]}#\n]|$)"#,
            )?,
            section: Regex::new(r"(?m)^\[[\w:. -]{2,}\][ \t]*$")?,
            windows: Regex::new(
                r#"(?:(?-u:\b)[A-Za-z]:|\\{2,4}[\w.$-]+)(?:\\{1,2}[^\\/:*?"'<>|\r\n\t]{1,80})+"#,
            )?,
            announced: Regex::new(r"(?-u:\b)(?:ssh|psql|kubectl|scp|rsync) ")?,
            unix: Regex::new(
                r#"(?:file://|[~.]{0,2})/[\p{L}\p{N}~@%+._/-]*[\p{L}\p{N}]|(?:[\p{L}\p{N}._-]+/)+[\p{L}\p{N}%+._-]*[\p{L}\p{N}]"#,
            )?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, &'static str, f32)) {
        let found: Found = &mut found;
        for (regex, group, slot, sure) in &self.places {
            let mut at = 0;
            while let Some(value) = regex.captures_at(text, at).and_then(|c| c.get(*group)) {
                let range = value.range();
                at = range.end.max(at + 1);
                while !text.is_char_boundary(at) {
                    at += 1;
                }
                accept(text, *slot, range, *sure, found);
            }
        }
        for m in self.commands.find_iter(text) {
            let name = m.as_str().trim_end().trim_end_matches(".exe");
            let command = COMMANDS
                .iter()
                .find(|command| command.names.contains(&name));
            if let Some((command, sure)) = command.zip(self.typed(text, m.start(), m.end())) {
                arguments(text, m.end(), command, sure, found);
            }
        }
        for (regex, slot) in &self.subcommands {
            for m in regex.find_iter(text) {
                if let (Some(sure), Some(word)) =
                    (self.typed(text, m.start(), m.end()), word(text, m.end()))
                {
                    let value = &text[word.clone()];
                    if !value.starts_with('-') {
                        let end = match slot {
                            Slot::User => value.find(':').unwrap_or(value.len()),
                            _ => value.len(),
                        };
                        accept(text, *slot, word.start..word.start + end, sure, found);
                    }
                }
            }
        }
        for (slot, body) in self.lists.captures_iter(text).filter_map(|list| {
            let slot = [(1, Slot::User), (2, Slot::Host), (3, Slot::Space)]
                .into_iter()
                .find_map(|(group, slot)| list.get(group).map(|_| slot))?;
            Some((slot, list.get(0)?.end()))
        }) {
            self.list(text, body, slot, found);
        }
        for m in self.section.find_iter(text) {
            inventory(text, m.end(), found);
        }
        for m in self.windows.find_iter(text) {
            folders(text, m.range(), '\\', found);
        }
        for m in self.unix.find_iter(text) {
            folders(text, m.range(), '/', found);
        }
    }

    /// `["ines.moreau", "hdiallo"]`, or one item on each line after a dash.
    fn list(&self, text: &str, start: usize, slot: Slot, found: Found) {
        let mut at = start;
        for _ in 0..200 {
            let Some(item) = self.item.captures(&text[at..]).and_then(|c| c.get(1)) else {
                break;
            };
            accept(text, slot, at + item.start()..at + item.end(), true, found);
            at += item.end();
            at += usize::from(text[at..].starts_with(['"', '\'']));
        }
    }

    /// Whether a command is typed here, and not spoken of: `None` in the
    /// middle of a word, `false` in a sentence.
    fn typed(&self, text: &str, at: usize, arguments: usize) -> Option<bool> {
        let before = &text[..at];
        if before.ends_with(|c: char| c.is_alphanumeric() || "_.-@=".contains(c))
            && !before.ends_with("COMMAND=")
        {
            return None;
        }
        let line = before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .trim_end_matches([' ', '/']);
        let opened = line.ends_with([
            '$', '#', '>', '%', '|', ';', '&', '`', '(', '"', '\'', '=', '❯', '➜',
        ]) || line.ends_with("/bin")
            || line.ends_with("/sbin")
            || [
                "sudo", "run:", "RUN", "CMD", "exec", "time", "nohup", "watch", "command:", "doas",
                "xargs", "do", "then",
            ]
            .iter()
            .any(|word| {
                line.strip_suffix(word)
                    .is_some_and(|head| !head.ends_with(char::is_alphanumeric))
            });
        let rest = text[arguments..].lines().next().unwrap_or_default();
        let alone = line.is_empty()
            && (rest.contains(" -")
                || rest.starts_with('-')
                || rest.contains([':', '\'', '"', '|'])
                || !rest.trim_end().contains(' '));
        // "reachable with ssh fjellrev -p 2222"
        let told = self.announced.is_match(&text[at..arguments])
            && rest
                .split(' ')
                .nth(1)
                .is_some_and(|next| next.starts_with('-'));
        Some(opened || alone || told)
    }
}

/// The machines under the title of a group, one on each line.
fn inventory(text: &str, start: usize, found: Found) {
    for line in text[start..].split_inclusive('\n').skip(1).take(500) {
        let name = line
            .split([' ', '\t', '\r', '\n'])
            .next()
            .unwrap_or_default();
        let rest = line[name.len()..].trim();
        let hosts = !name.is_empty()
            && !name.starts_with(['[', '#', ';'])
            && !name.contains('=')
            && rest
                .split_whitespace()
                .all(|pair| pair.find('=').is_some_and(|at| at > 0));
        if !hosts {
            break;
        }
        let place = line.as_ptr() as usize - text.as_ptr() as usize;
        accept(text, Slot::Host, place..place + name.len(), true, found);
    }
}

fn accept(text: &str, slot: Slot, range: Range<usize>, sure: bool, found: Found) {
    let value = &text[range.clone()];
    let kept = value.trim_end_matches(['.', ',', ':', '/', '-']);
    let range = range.start..range.start + kept.len();
    match slot {
        Slot::Remote => remote(text, range, sure, found),
        Slot::Branch => branch(text, range, found),
        Slot::Host if kept.contains(['@', ':']) => remote(text, range, sure, found),
        _ => {
            if let Some((entity, score)) = fits(slot, kept, sure) {
                found(range, entity, score);
            }
        }
    }
}

/// `user@host:path`, or a path alone.
fn remote(text: &str, range: Range<usize>, sure: bool, found: Found) {
    let value = &text[range.clone()];
    let host_end = value.find([':', '/']).unwrap_or(value.len());
    let (user, host) = match value[..host_end].split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, &value[..host_end]),
    };
    // "./dist/", "C:\x", "file.txt"
    if user.is_none() && !value[host_end..].starts_with(':') || host.len() < 2 {
        return;
    }
    if let Some(user) = user {
        accept(
            text,
            Slot::User,
            range.start..range.start + user.len(),
            sure,
            found,
        );
    }
    let start = range.start + host_end - host.len();
    if host.contains(char::is_alphabetic) {
        accept(text, Slot::Host, start..start + host.len(), sure, found);
    }
}

/// `feature/talbot-export`: the part with the name of somebody.
fn branch(text: &str, range: Range<usize>, found: Found) {
    let mut at = range.start;
    for part in text[range].split('/') {
        let place = at..at + part.len();
        at += part.len() + 1;
        let stranger = part.split(['-', '_', '.']).any(|piece| {
            piece.len() >= 4
                && worst(piece) >= Piece::Unknown
                && piece.chars().all(char::is_alphabetic)
        });
        if stranger && !is_invented(part) && !is_public_model(part) {
            found(place, RESOURCE, NOT_SWEPT);
        }
    }
}

/// The next argument, without its quotes.
fn word(text: &str, at: usize) -> Option<Range<usize>> {
    let rest = &text[at..];
    let start = at + rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let first = text[start..].chars().next()?;
    if matches!(first, '"' | '\'') {
        let inner = &text[start + 1..];
        let end = inner.find([first, '\n'])?;
        return (end > 0).then_some(start + 1..start + 1 + end);
    }
    let end = text[start..]
        .find(|c: char| c.is_whitespace() || "|;&<>\"'`(){}$".contains(c))
        .map_or(text.len(), |end| start + end);
    (end > start).then_some(start..end)
}

fn arguments(text: &str, at: usize, command: &Command, sure: bool, found: Found) {
    let line = text[at..].find('\n').map_or(text.len(), |end| at + end);
    let mut at = at;
    let mut places: Vec<Range<usize>> = Vec::new();
    // Longer lines are scripts, read again at their next command.
    for _ in 0..24 {
        let Some(argument) = word(text, at).filter(|word| word.end <= line) else {
            break;
        };
        if !text[at..argument.start]
            .trim_matches([' ', '\t', '"', '\''])
            .is_empty()
        {
            break;
        }
        at = argument.end + usize::from(text[argument.end..].starts_with(['"', '\'']));
        let value = &text[argument.clone()];
        if !value.starts_with('-') {
            places.push(argument);
            continue;
        }
        let (name, glued) = match value.split_once('=') {
            Some((name, value)) => (name, Some(value.len())),
            None => (value, None),
        };
        let Some((_, slot)) = command.options.iter().find(|(option, _)| *option == name) else {
            continue;
        };
        let place = match glued {
            Some(0) | None => word(text, at).filter(|word| word.end <= line),
            Some(length) => Some(argument.end - length..argument.end),
        };
        let Some(place) = place.filter(|place| !text[place.clone()].starts_with('-')) else {
            continue;
        };
        if glued.is_none() {
            at = place.end + usize::from(text[place.end..].starts_with(['"', '\'']));
        }
        if let Some(slot) = slot {
            accept(text, *slot, place, true, found);
        }
    }
    match command.rest {
        Rest::None => {}
        Rest::Last(slot) => {
            if let Some(place) = places.pop() {
                accept(text, slot, place, sure, found);
            }
        }
        Rest::Each(slots) => {
            for (number, place) in places.into_iter().enumerate() {
                if let Some(slot) = slots.get(number).or(slots.last()).copied().flatten() {
                    accept(text, slot, place, sure, found);
                }
            }
        }
    }
}

/// Folders that hold one folder for each customer, project or person.
#[rustfmt::skip]
const CONTAINERS: &[&str] = &[
    "clients", "client", "customers", "customer", "tenants", "tenant", "clientes", "kunden", "klanten", "clienti", "partners", "partenaires", "suppliers", "fournisseurs",
    "dossiers", "dossier", "projets", "projects", "projekte", "proyectos", "chantiers", "affaires", "brands", "marques", "partage", "partages", "shares", "share", "commun",
    "overlays", "srv", "stores", "magasins", "agences", "companies", "orgs", "organizations", "repos", "workspace", "workspaces", "sites", "documents", "bureau", "desktop",
    ".kube", ".ssh", ".aws", "inventories", "inventory", "host_vars", "group_vars", "users", "home", "utilisateurs", "patients", "cases", "matters", "contrats", "contracts", "exports", "archives", "archive",
];

/// Where the folders of an organisation start, in lowercase.
const ROOTS: &[&str] = &[
    "srv",
    "mnt",
    "data",
    "home",
    "users",
    "media",
    "backup",
    "backups",
    "volumes",
    "workspace",
    "partage",
    "shares",
    "www",
];

/// Folders of programs: nothing below is named after a customer.
#[rustfmt::skip]
const PROGRAMS: &[&str] = &[
    "node_modules", "site-packages", "dist-packages", "vendor", "target", "lib", "lib64", "libexec", "bin", "sbin", "include", "usr", "proc", "sys", "dev", "run", "etc",
    "windows", "program files", "program files (x86)", "programdata", "appdata", "system32", "winsxs", "src", "tests", "test", "docs", "doc", "man", "share/doc", "packages",
    "registry", ".git", ".cargo", ".cache", ".npm", ".venv", "venv", "build", "dist", "assets", "static", "public", "library", "applications", "framework", "kernel", "drivers",
    ".local", ".config", ".claude", ".rustup", ".nvm", "crates", "examples",
];

/// Whether a folder of this name holds one folder for each customer.
pub(crate) fn is_container(folder: &str) -> bool {
    CONTAINERS.contains(&folder.to_lowercase().as_str())
}

fn folders(text: &str, range: Range<usize>, separator: char, found: Found) {
    let path = &text[range.clone()];
    // The page of a site says nothing of who reads it.
    let site = separator == '/'
        && (text[..range.start].ends_with(':') || text[..range.start].ends_with("://"));
    if site && !path.starts_with("file:") || path.len() > 400 {
        return;
    }
    let mut at = range.start;
    let mut above = String::new();
    let (mut rooted, mut program) = (separator == '\\', false);
    let parts: Vec<&str> = path.split(separator).collect();
    let count = parts.len();
    for (number, part) in parts.into_iter().enumerate() {
        let start = at;
        at += part.len() + 1;
        if part.is_empty() {
            continue;
        }
        let lower = part.to_lowercase();
        let server = separator == '\\' && number > 0 && above.is_empty();
        let last = number + 1 == count;
        let inside = !above.is_empty();
        let held = CONTAINERS.contains(&above.as_str()) && (rooted || !program);
        if server {
            accept(text, Slot::Host, start..start + part.len(), true, found);
        } else if inside && (held || rooted && !program) && !CONTAINERS.contains(&lower.as_str()) {
            // `~/.kube/lumiere-prod.yaml`, `~/.ssh/cobalt.pem`
            let keys = matches!(above.as_str(), ".kube" | ".ssh" | ".aws");
            let stem = match part.rsplit_once('.').filter(|_| keys && last) {
                Some((stem, _)) if !stem.is_empty() => stem,
                _ => stem(part, last),
            };
            if keys && !is_foreign(stem) {
                above = lower;
                continue;
            }
            let least = match held && !(last && stem.len() < part.len()) {
                true => Piece::Word,
                false => Piece::Unknown,
            };
            let home = matches!(above.as_str(), "home" | "users" | "utilisateurs");
            if home {
                accept(text, Slot::User, start..start + stem.len(), true, found);
            } else if (has_piece(stem, least) || held && is_coined(stem))
                && !is_invented(stem)
                && !is_public_model(stem)
                && !is_shared_account(stem)
            {
                let score = if held && worst(stem) >= Piece::Unknown {
                    IDENTIFIER
                } else {
                    NOT_SWEPT
                };
                found(start..start + stem.len(), RESOURCE, score);
            }
        }
        program |= PROGRAMS.contains(&lower.as_str()) || lower.starts_with('.') && lower.len() > 2;
        if ROOTS.contains(&lower.as_str()) && (program || number <= 2) {
            (rooted, program) = (true, false);
        }
        above = lower;
    }
}

/// A file without its extension. Files of code are named by what they do.
fn stem(part: &str, last: bool) -> &str {
    match part
        .rsplit_once('.')
        .filter(|(stem, end)| last && !stem.is_empty() && (2..=5).contains(&end.len()))
    {
        Some((stem, end)) if crate::compound::is_data_file(&end.to_lowercase()) => stem,
        Some(_) => "",
        None => part,
    }
}

/// Whether a piece of four letters or more is at least `least`.
fn has_piece(value: &str, least: Piece) -> bool {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|piece| piece.chars().count() >= 4)
        .any(|piece| worst(piece) >= least)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        Slots::new()
            .unwrap()
            .find(text, |range, _, _| found.push((range.start, &text[range])));
        found.sort();
        found.dedup();
        found.into_iter().map(|(_, value)| value).collect()
    }

    #[test]
    fn arguments_of_commands_are_told_by_their_place() {
        for (text, expected) in [
            ("$ ssh orchid-barn uptime", vec!["orchid-barn"]),
            ("scp -P 22 a.txt lantern:/tmp/", vec!["lantern"]),
            (
                "psql -h barn-sales -U svc_paie -d orchids -c 'select 1'",
                vec!["barn-sales", "svc_paie", "orchids"],
            ),
            ("$ kubectl -n orchid get pods", vec!["orchid"]),
            ("# useradd -m -s /bin/sh svc_paie", vec!["svc_paie"]),
            ("GRANT SELECT ON t TO orchid_reader;", vec!["orchid_reader"]),
            (
                "db.lan:5432:ventes_nord:lecteur:x\n",
                vec!["ventes_nord", "lecteur"],
            ),
            (
                "svc_paie:x:1004:1004::/var/empty:/bin/false",
                vec!["svc_paie"],
            ),
        ] {
            assert_eq!(found(text), expected, "{text}");
        }
    }

    #[test]
    fn folders_are_told_by_the_one_above() {
        for (text, expected) in [
            (r"S:\Dossiers\Orchid\note.txt", vec!["Orchid"]),
            (
                r"\\barnstore\commun\Clients\Orchid Barn\plan.dwg",
                vec!["barnstore", "Orchid Barn"],
            ),
            ("/mnt/partage/Orchid/x.xlsx", vec!["Orchid"]),
        ] {
            assert_eq!(found(text), expected, "{text}");
        }
    }

    #[test]
    fn words_of_every_company_stay_in_clear() {
        for text in [
            "ssh hangs at the first packet",
            "ssh connection refused by the server",
            "$ kubectl -n kube-system get pods",
            "$ docker logs web -f",
            "$ ssh your-server",
            "$ psql -h localhost -U postgres -d postgres",
            "ping the server before the deploy",
            "CREATE DATABASE test;",
            "/usr/lib/python3/dist-packages/orchid/x.py",
            "http://redis:6379/0",
            "root:x:0:0:root:/root:/bin/bash",
            "git checkout main",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }
}
