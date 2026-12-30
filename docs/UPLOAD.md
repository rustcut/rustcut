# Uploading to YouTube, TikTok and Instagram

What there is: after an export the window has **Upload it to YouTube, TikTok, Instagram**. That opens the upload page in the browser and shows the file in its folder. "Copy title" and "Copy description" have the rest, with chapters and credits. It needs no account with us, no key and no permission of anybody, and it works for everybody today (`src/ui/export/share.rs`).

This page says what a real upload out of rustcut would take. All of it was read in the documentation on 30 December 2026. Where only a guess is possible it says so.

## In short

| | YouTube | TikTok | Instagram |
|---|---|---|---|
| Who registers | the owner, once | the owner, once | the owner, once |
| Costs | nothing | nothing | nothing |
| Secret inside the program | optional for desktop programs | **required**, and may not be public | required |
| Before a review | everybody sees a warning, 100 users at most, videos can be public | 5 users a day, only private accounts, only private videos | only people of the team |
| Review | up to 10 days for the login | several days to two weeks for the app, then an audit without a stated time | app review by Meta |
| Limit | 100 uploads a day for all users of rustcut together | about 15 a day for each account | 100 a day for each account, professional accounts only |
| Needs a server of ours | no | yes, for the secret | yes, for the secret |
| Worth it | **yes, first** | later, as a draft | no |

**A client id of one's own for each user** is not realistic. It means a Google Cloud project, a consent screen and a test user list for somebody who wants to put a video online. While such a project is in "Testing", its login ends [after 7 days](https://support.google.com/cloud/answer/15549945). TikTok refuses apps [for private or personal use](https://developers.tiktok.com/doc/app-review-guidelines) altogether. As a hidden field for those who have one already it would work with YouTube.

## YouTube

**What changed.** From 2020 on, videos from projects without an audit stayed private for good, which is why small programs had no upload. [Since 2 November 2026 that is over](https://developers.google.com/youtube/v3/revision_history): they can be public or unlisted, and an [audit](https://developers.google.com/youtube/v3/guides/quota_and_compliance_audits) is only needed for more than the normal quota.

**Quota.** [100 uploads a day](https://developers.google.com/youtube/v3/determine_quota_cost) for the whole project, so for all users together, and 10,000 units for everything else (a thumbnail costs 50). The 101st person of a day gets an error until midnight in California. More is free, but wants the audit.

**The secret.** For desktop programs Google says themselves that they [can not keep one](https://developers.google.com/identity/protocols/oauth2/native-app). It is optional there, the login is protected by PKCE. But the [developer policies](https://developers.google.com/youtube/terms/developer-policies) also say: do not "embed your API Credentials in open source projects". So the client id must not be in the repository. It would come from the machine that builds releases, like `RUSTCUT_FREESOUND_KEY`, and a build without it has no button. Whether an id inside a published program is fine with them is not written anywhere, **ask them in the audit form or on their support page before it goes out**. The same policy wants exactly one project for rustcut, so no second one to get around the quota.

### What the owner does

1. A Google account for the project, not a private one. Its address is seen on the consent screen.
2. [Google Cloud console](https://console.cloud.google.com/): new project "rustcut", switch on **YouTube Data API v3**.
3. **Google Auth Platform**, Branding: name, logo, support address, home page `https://rustcut.github.io`, a privacy policy **on the same domain**. It has to say what is read (nothing but the name of the channel), that tokens stay on the computer of the user, how to take the permission back, and link the [YouTube terms](https://www.youtube.com/t/terms) and [Google's privacy policy](https://policies.google.com/privacy). Such a page does not exist yet.
4. Show in the [Search Console](https://search.google.com/search-console) that the domain is ours.
5. Data Access: only `https://www.googleapis.com/auth/youtube.upload`. It can upload and nothing else, not read and not delete.
6. Clients: new one, type **Desktop app**. The client id goes to the machine that builds releases and nowhere else.
7. Audience: **In production**. From now on it works, with the screen "Google hasn't verified this app" and [for 100 people in all](https://support.google.com/cloud/answer/15549945), which can never be set back.
8. Verification Center: [submit for verification](https://developers.google.com/identity/protocols/oauth2/production-readiness/sensitive-scope-verification) with a reason for the scope and a video on YouTube that shows the login and an upload. They say up to 10 days. After that there is no warning and no limit of 100 people. We found no fee for a scope of this kind.
9. When 100 uploads a day are not enough: the [audit and quota form](https://support.google.com/youtube/contact/yt_api_form). They name no time.

### How it would be built

About 400 lines, no new crate. It was not built now: without a client id nobody can try the real thing, and steps 3 and 8 decide what the window has to say.

- `src/upload.rs`: **login** in the browser of the user. A `TcpListener` on `127.0.0.1` with a port of the system, `code_verifier` from the random numbers of the system, `code_challenge` S256 (`fetch::sha256`, as base64url), `state` compared. One answer is taken, then the door is closed, after five minutes in any case.
- **Requests** by curl as everywhere (`update.rs`): token and body through stdin, never as an argument, because other programs can read those. `https` only, no redirects.
- **Tokens:** only the refresh token is kept, in the keyring as a third entry of `NAMES` in `ui/settings/secrets.rs`. Without a keyring it is not kept at all and one logs in again: other than the key for Freesound it can publish in somebody's name. "Log out" also revokes it at `https://oauth2.googleapis.com/revoke`.
- **Upload:** resumable. `POST /upload/youtube/v3/videos?uploadType=resumable&part=snippet,status` gives an address, the file goes there with `PUT`. After a break `Content-Range: bytes */SIZE` asks how much arrived. Progress and Stop as in `fetch.rs`. That address is a key too and gets into no log.
- **The window:** title, description, private, unlisted or public, made for kids or not (YouTube wants an answer), one button. Beginning with **private**: the API publishes at once when nothing is said. Above the button stands the name of the channel, and that uploading means agreeing to the YouTube terms.
- **Errors in words:** quota used up (tomorrow, or in the browser now), permission taken back, no channel yet, title longer than 100 letters or with < and >, description over 5000.
- **Tests** against the small server of `freesound/tests.rs`: a wrong `state`, a break in the middle, an expired token, a full quota, and that no token is in an error or an argument.

## TikTok

- The [exchange of the code for a token](https://developers.tiktok.com/doc/oauth-get-a-user-access-token) wants the `client_secret` also from desktop programs, besides PKCE, and [it must never be shown to users](https://developers.tiktok.com/doc/oauth-user-access-token-management). A program that everybody can download can not promise that. So it needs **a small server** that adds the secret, which we do not have and which would see tokens of people.
- Posting directly without an [audit](https://developers.tiktok.com/doc/content-sharing-guidelines): 5 people in 24 hours, their accounts have to be private, and so are the videos. After it, TikTok prescribes the window in detail: name of the account, who may see it without a choice made beforehand, comments, duets and stitches off at first, the music declaration.
- As a [draft](https://developers.tiktok.com/doc/content-posting-api-get-started-upload-content) (`video.upload`) it is easier: the video arrives in the inbox of the app and is finished there. That also needs the approved app, and 5 drafts can wait at a time.
- [App review](https://developers.tiktok.com/doc/getting-started-faq): several days to two weeks. It wants a real website, terms, a privacy policy and a video of the finished thing, "still in development" is refused.

**Advice:** leave it at the upload page. If there is a server one day, build the draft, not the direct post.

## Instagram

[Publishing](https://developers.facebook.com/docs/instagram-platform/content-publishing/) works for professional accounts only. A file from the computer needs Facebook Login for Business, otherwise it has to lie on a public server. Besides that an app at Meta and its review. Most people who make videos with rustcut could not use it.

**Advice:** the upload page, for good.

## Not checked

The login, an upload and the verification were not tried, there is no project at Google or TikTok. The times are what they say about themselves. That the pages for uploading open was checked without an account, as far as their login.
