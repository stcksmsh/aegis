# Translating Aegis

## Translate on Weblate

Translators work on [Weblate](https://hosted.weblate.org/projects/aegis/app/), in a web browser. Nothing to install.

1. Open the [Aegis translation page](https://hosted.weblate.org/engage/aegis/) and sign in with GitHub or an email address.
2. Pick a language to improve, or add a new one.
3. Translate. Weblate sends your changes to Aegis as a pull request.

Please follow the rules below.

## Rules for translations

Every text Aegis shows lives in `locales/`: one JSON file per language, in the i18next format
that Weblate and Crowdin read.

- `locales/en.json` is the source. New texts are added here first; anything missing from
  another language shows in English.
- `locales/sr.json` is Serbian in Cyrillic. Serbian Latin (`sr-Latn`) is made from it letter by
  letter, so there is no separate Latin file to keep up to date.
- `{{name}}` is filled in by Aegis: keep it as is, wherever it fits in your sentence.
- Keys ending in `_one`, `_few`, `_other` are plural forms ("1 копија / 2 копије / 5 копија").
  Weblate shows the forms your language needs.
- `kit_readme` is the name of the restore instructions file on the drive for that language
  (`README.txt`, `PROCITAJ.txt`). Those instructions exist only in English and Serbian, so every
  other language uses `README.txt` whatever its translation says.
- `erase_word` is the word people type to confirm erasing a drive. Aegis accepts only the word
  in the app's language, not the English `ERASE`, so use the same word in every text that asks
  for it.
- If your language has a formal and an informal "you", always use the formal one (Spanish
  usted, French vous, German Sie, Serbian ви), in every text, buttons included.
- Plain text only: no HTML. Aegis shows every translation as text.

`cargo test` checks that `sr.json` has every key of `en.json` and the same `{{…}}` values.

Do not add `sr_Latn` in Weblate: Serbian Latin is generated from Cyrillic.

## When a language shows up in Aegis

A language appears in Aegis by itself once about 95% of it is translated (a text with plural
forms counts once, when its `_other` form is done). No code change is needed: the next release
picks up every file in `locales/`. Below that it stays hidden, and Aegis keeps using English.

- `language_name` is the name of your language in your language ("Svenska", "Français"). It is
  what the Language box in Settings shows.
- Aegis follows the computer's language when it matches one that is offered (Swedish for
  `sv-SE` or `sv-FI`).
- Plural forms: the app's screens pick the right form for every language. Notifications know
  the rules for Serbian and for languages with only "one" and "other"; any other language
  needs its rule added to `plural_form()` in `apps/agent/src/i18n.rs`. A form with no text
  falls back to the `_other` form.

## Maintainers

Weblate component settings (project `aegis`, component `app`): file format "i18next JSON file v4", file mask `locales/*.json`, monolingual base file `locales/en.json`. Weblate pushes changes as pull requests. The GitHub webhook `https://hosted.weblate.org/hooks/github/` is installed, so Weblate sees new English texts.
