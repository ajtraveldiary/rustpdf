# Upload Rustic PDF to the Microsoft Store

What to do for the first version, what to do for every update, and the Store's rules. The texts and pictures to fill in
are in [listing/listing.md](listing/listing.md).

The rules are from [Microsoft Store Policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies)
7.20, in force since 22 October 2026, read on 1 January 2027. Microsoft changes them now and then, so look at that page
before a big release.

## Before you upload

Run the commands in PowerShell, in the main folder of the project.

- [ ] `version` in `Cargo.toml` is right, and higher than the version in the Store. See [Version numbers](#version-numbers).
- [ ] The three checks in [CONTRIBUTING.md](../CONTRIBUTING.md#before-committing) pass.
- [ ] Everything is committed and has its tag, such as `v1.0.0`. Pushing the tag also publishes that version on GitHub.
- [ ] [PRIVACY.md](../PRIVACY.md) is still true, and its newest text is on GitHub in `main`. The Store page links to it.
- [ ] The package is built from the commit with the tag:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\build.ps1
```

This makes `target\store\RusticPDF_<version>_x64.msix`. **Upload that file.** Never upload the one that ends in
`_test.msix`: it has a made-up identity, and the Store refuses it. The package is not signed, and doesn't have to be.
The Store signs it after it passes.

### Try the package

This needs Developer Mode, in the Windows settings. First remove the copy that is installed. That also clears the
app's list of recent files and its scanner calibration:

```powershell
Get-AppxPackage AbhijithB.RusticPDF | Remove-AppxPackage
```

Then install the new build and open it from the Start menu:

```powershell
Add-AppxPackage -Register target\store\layout\AppxManifest.xml
```

- [ ] It starts quickly, and each of the six tools makes a file.
- [ ] Scan to PDF says so when there is no scanner.
- [ ] There is no Check for updates button. The Store does that.

This copy runs from `target\store\layout`, so remove it with the first command before you build again. Also remove it
before you install the app from the Store.

### Run Microsoft's own test

The Store runs the Windows App Certification Kit on every package, so run it first. It needs the installed copy from
the step above, and PowerShell opened with **Run as administrator**, in the main folder of the project:

```powershell
& "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe" reset
```

```powershell
& "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe" test -packagefullname (Get-AppxPackage AbhijithB.RusticPDF).PackageFullName -reportoutputpath "$PWD\target\store\certification.xml"
```

- [ ] The report says it passed. Fix what failed before you upload.

## The first version

The name is reserved already: its identity is in [identity.json](identity.json). **Publish within three months of
reserving it**, or Microsoft gives the name up.

Open [Partner Center](https://partner.microsoft.com/dashboard), choose Rustic PDF and click **Start submission**. Then
fill in each part:

1. **Pricing and availability**
   - Base price: **Free**.
   - Markets, discoverability and schedule: leave them as they are. That means everywhere, and as soon as it passes.
   - Audience: **Public**. To let only some people try it first, choose Private audience now. Once the app has been
     public, it can't become private again.
2. **Properties**
   - Category, website and support: copy them from [listing.md](listing/listing.md#properties).
   - Privacy policy: always fill in the address, whatever you answer about personal information. Microsoft requires a
     policy for every desktop app. If the form answers Yes by itself, because of what the package may do, leave it.
   - Product declarations: leave the ones that are ticked. Don't tick purchases outside the Store or generative AI,
     because the app has neither. Only tick accessibility if you have tested for it.
3. **Age ratings**
   - Choose the category that fits a utility or productivity app, and answer every question truthfully. The app has no
     violence, chat, shared content, purchases or ads, and doesn't share the user's location.
   - Your publisher name and email address are shared with IARC, which gives the rating.
4. **Packages**
   - Upload the `.msix`, and wait until it says Validated.
   - Devices: only Windows Desktop.
5. **Store listings**
   - Add only English (United States), the language of the app.
   - Copy the descriptions, features and search terms from [listing.md](listing/listing.md), and upload the pictures.
   - Leave What's new empty for the first version.
6. **Submission options**
   - Restricted capabilities: copy [Why it needs runFullTrust](listing/listing.md#why-it-needs-runfulltrust).
   - Notes for certification: copy [that text](listing/listing.md#notes-for-certification) too.
   - Publishing: leave it on as soon as it passes, or choose to publish it yourself.

Click **Submit for certification**.

## After you submit

- **It can take up to three business days.** Microsoft tests for malware, runs the certification kit and checks the
  content. It also reads why the app needs runFullTrust, which can take longer.
- **If it passes**, it is published. The page shows up about 15 minutes later.
- **If it fails**, you get a report with the rule that was broken. Fix that, and submit again. If you think it is a
  mistake, write to reportapp@microsoft.com.
- **You can't cancel** once publishing has begun.
- Microsoft also checks apps later, and can remove one that breaks the rules.

Then install it from the Store on a PC and try it once.

## Every update

1. Do everything under [Before you upload](#before-you-upload).
2. In Partner Center, open Rustic PDF and click **Start update**. It starts as a copy of the last submission.
3. In **Packages**, upload the new `.msix`.
4. In **Store listings**, write What's new, and change the texts and pictures that are no longer right. Change
   `listing.md` first.
5. Do **Age ratings** again if the app now does something that could change its rating.
6. Click **Submit for certification**.

For a risky update, tick gradual rollout in Packages and start with, for example, 5% of users. Raise it later on the
Overview page. You must finalize or halt the rollout before you can make another submission.

To change only texts or pictures, do the same without a new package.

A release on GitHub doesn't reach people who have the Store version, and the other way round. Publish in both places.

### Version numbers

- The Store wants four numbers. `build.ps1` adds the last one, which must be 0: `1.0.1` becomes `1.0.1.0`.
- The first number can't be 0, so `0.9.0` is refused.
- PCs get the highest version. An update with the same or a lower number reaches nobody who has the app already.
- **You can't take a version back.** People who have a bad version keep it until there is a higher one. So fix it, or go
  back to the old code, and publish that with a higher number.

## The Store's rules

These are the ones that matter for this app. The number is the one in Microsoft's policies.

### The Store page

| Rule | What it means here |
|---|---|
| 10.1.1 Be accurate | Texts and pictures show what the app really does, with its limits and the devices it needs, such as a scanner. Take new screenshots when the app looks different |
| 10.1.1 The name | Only "Rustic PDF". No slogans or search words behind it, and nobody else's name or logo |
| 10.1.3 Search terms | At most seven, about this app. No prices and no names of other products, such as Adobe or Acrobat |
| 10.7 Languages | Only list a language if the app and the description are in it |
| 11.1 For everyone | The page itself has to be suitable for a 12+ rating or lower |
| 11.2 Other people's work | Only use fonts, icons and pictures you made or have a licence for. Keep the licence of Google Sans in the package |
| 11.11 Age rating | Required, and has to stay right |

Limits for the texts and pictures:

| What | Limit |
|---|---|
| Description | 10,000 characters, without HTML, code or web addresses |
| Short description | 1,000 characters, but some places show only the first 270 |
| Features | 20, of 200 characters each |
| What's new | 1,500 characters |
| Screenshots | 1 to 10, and Microsoft recommends at least 4. PNG, 1366 x 768 pixels or larger, at most 50 MB each |
| App tile icon | PNG of 300 x 300 pixels |

### The app

| Rule | What it means here |
|---|---|
| 10.1.2, 10.4.2 It works | Every tool works, and the app starts quickly, keeps responding and doesn't crash |
| 10.2 Security | No malware, no turning off Windows protection, and nothing that harms the PC |
| 10.2.2 No code from elsewhere | The Store version may not download code that changes what the app does. Its own updater is off, and has to stay off |
| 10.2.3 No extras | Never offer to install other programs |
| 10.2.4 Needs nothing else | If the app ever needs another program, say so at the very start of the description |
| 10.2.7 Uninstalling | It has to uninstall cleanly |
| 10.2.8 Windows settings | Don't change any without asking, including the default app for PDFs |
| 10.3 Can be tested | Tell the testers in the notes how to try everything, and that there is no account |
| 10.5.1 Privacy policy | Always needed for a desktop app, even though this one collects nothing |
| 10.6 Permissions | Only ask for what the app uses, and explain it. Now that is only runFullTrust |

### If the app changes

Some new features bring rules of their own. Read them before you build the feature:

| If you add | Then |
|---|---|
| Going online, accounts or statistics | Change PRIVACY.md first, and the answer about personal information (10.5). Accounts also need a test account in the notes (10.3.1) |
| Payments or subscriptions | The rules for money (10.8), and perhaps a company account (10.14) |
| Ads | The rules for ads (10.10), and the age rating again |
| Generative AI | Say so on the page and in Partner Center, and let users report bad results (11.16) |
| Another permission in `AppxManifest.xml` | If it is a restricted one, Microsoft has to approve it, as with runFullTrust |

## Microsoft's pages

- [Store policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies)
- [Making a submission](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/create-app-submission)
- [What the package has to be like](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements)
- [Screenshots and pictures](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/screenshots-and-images)
- [Certification](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-certification-process)
- [Updates](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/publish-update-to-your-app-on-store)
- [Gradual rollout](https://learn.microsoft.com/en-us/windows/apps/publish/gradual-package-rollout)
- [Windows App Certification Kit](https://learn.microsoft.com/en-us/windows/uwp/debug-test-perf/windows-app-certification-kit)
