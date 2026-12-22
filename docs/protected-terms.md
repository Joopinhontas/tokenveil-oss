# Protected terms

Names that no detection can guess, because they look like any other word: customers, projects, sites, code names. They are masked in every message, file and request of the gateway.

## Who sees what

- Everybody can protect a term for themselves, in **Protected terms**.
- What an administrator adds protects everybody. Employees read that such terms exist, not which ones. The names of the lists, their terms and their content are encrypted in the database, and appear neither in the logs nor in the audit log, which only counts them.
- A masked word still shows its category to who wrote it: `<CLIENT_1>` says that the word is protected.

## Import a list

**Protected terms, Add a list**: paste names, one per line, or choose a CSV or text file. A table may have a header. Columns called name, customer, project, site, domain and the like hold the terms, and a column called type or category gives the name of the token, line by line. The other columns are not read. 100,000 terms per list, 100 lists.

Nothing is stored before the preview was shown. It tells:

- how many terms will be protected, by category, and how many duplicates were dropped;
- the names that are also protected without their legal form: `Novalys SAS` also protects `Novalys`;
- the terms set aside, with the reason: too short, only a number, common word, first name, town, technical word, public site. `Orange` would mask the fruit, and `Pierre` every stone. Tick those you want all the same.

Replace a list to update it: the new content takes the place of the old one, the other lists do not move. An export of the customers of the CRM can be given again every month.

## Names of the directory

Off by default. With an [LDAP directory](install/ldap.md) and its read account, an administrator can protect the full names, addresses and user names of the employees, and the names of the groups. They are read again every hour. When the directory does not answer, the older ones stay protected.

A first name or a family name is never protected alone: `Pierre Martin` does not mask every "pierre".
