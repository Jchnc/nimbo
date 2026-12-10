# Google Cloud setup

Nimbo signs in with OAuth 2.0 (PKCE, loopback redirect) and talks to the Google Drive API. You
need to register the app once and obtain a client ID and secret. The Google Cloud Console UI
changes occasionally; if a label differs, look for the equivalent under **Google Auth
Platform**.

## 1. Create a project

1. Open <https://console.cloud.google.com/> and sign in.
2. Open the project picker, choose **New project**, name it (for example `nimbo`) and create it.
3. Make sure the new project is selected.

## 2. Enable the Google Drive API

1. Go to **APIs & Services > Library**.
2. Search for **Google Drive API** and click **Enable**.

## 3. Configure Google Auth Platform

Open **Google Auth Platform** (<https://console.cloud.google.com/auth/overview>) and click
**Get started** if the project is new.

1. **Branding**: app name (`Nimbo`), user support email, developer contact email. Logo and
   links are optional for personal use.
2. **Audience**: choose **External**.
3. **Data Access**: click **Add or remove scopes** and add:
   - `openid`
   - `.../auth/userinfo.email`
   - `.../auth/userinfo.profile`
   - `https://www.googleapis.com/auth/drive`

   The `drive` scope is classified as restricted. It is required for a full file manager.
4. **Publish to production**: on **Audience**, click **Publish app** and confirm.

   Leave the app in **Testing** only for short experiments: in testing mode refresh tokens
   expire after 7 days and you must sign in again.

### About the unverified-app warning

An app published to production that uses restricted scopes is unverified until it passes
Google's verification (which, for the `drive` scope, includes a security assessment). While
unverified:

- Sign-in shows a "Google hasn't verified this app" screen. Click **Advanced** and then
  **Go to Nimbo (unsafe)** to continue. This is expected for personal use.
- The app is limited to 100 users over its lifetime. Distributing Nimbo widely would require
  completing verification, which is out of scope for now.

## 4. Create the OAuth client

1. Go to **Google Auth Platform > Clients** and click **Create client**.
2. Application type: **Desktop app**. Name it `Nimbo Desktop`.
3. Click **Create** and copy the **Client ID** and **Client secret** (or download the JSON).

Google does not treat the secret of a desktop client as confidential, but do not commit it or
paste it into issues.

## 5. Store the credentials

### Local development

Create `config.local.toml` in the Nimbo config directory (see the README). The file is ignored
by git.

```toml
[oauth]
client_id = "123456789-abcdef.apps.googleusercontent.com"
client_secret = "GOCSPX-xxxxxxxxxxxxxxxx"
```

Alternatively, set the environment variables `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`.

### GitHub release builds

The release workflow reads two repository secrets and embeds them at compile time. With the
GitHub CLI, from the repository directory:

```sh
gh secret set GOOGLE_CLIENT_ID --body "123456789-abcdef.apps.googleusercontent.com"
gh secret set GOOGLE_CLIENT_SECRET --body "GOCSPX-xxxxxxxxxxxxxxxx"
```

Or use **Settings > Secrets and variables > Actions > New repository secret**.

## Credential resolution order

User config file, then environment variables, then values embedded at compile time.
