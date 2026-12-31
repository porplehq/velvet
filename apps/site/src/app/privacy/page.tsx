import type { Metadata } from "next";
import { Article, Contact, Email } from "@/components/Article";
import { policy } from "@/policy";

export const metadata: Metadata = {
  title: "Privacy policy: Velvet Tasks",
  description: "What Velvet Tasks and Velvet Tasks Sync store, and what we can't see.",
};

export default function Privacy() {
  return (
    <Article title="Privacy policy" dated>
      <p>
        Velvet Tasks is made by Porple LLC. You can use the app without an account, and then your tasks stay on your device. If you use Velvet Tasks Sync, your tasks are
        encrypted on your device before they reach us, and we can&apos;t read them.
      </p>
      <p>
        This policy covers <a href="https://velvettasks.app">velvettasks.app</a> and <a href="https://get.velvettasks.app">get.velvettasks.app</a>, the Velvet Tasks apps and Velvet Tasks Sync, our paid sync service. If you sync with a server that you or
        someone else runs, that person is responsible for the data on it, not us.
      </p>

      <h2>What we don&apos;t do</h2>
      <ul>
        <li>We don&apos;t sell your data or share it for advertising.</li>
        <li>We don&apos;t put analytics, ads or tracking in the apps. One part made by Google, the Android app&apos;s QR code scanner, sends Google technical data: see below.</li>
        <li>We don&apos;t have your encryption key, so we can&apos;t read your tasks or recover them if you lose it.</li>
      </ul>

      <h2>What Velvet Tasks Sync stores</h2>
      <ul>
        <li>
          <strong>Your account:</strong> your email address, whether you confirmed it, a scrambled (hashed) form of your password, random account IDs (they don&apos;t say who you are), and when the account was
          made.
        </li>
        <li>
          <strong>Your tasks:</strong> encrypted data only. We can see how much there is and when it changes, but not what it says.
        </li>
        <li>
          <strong>Your devices:</strong> each signed-in device or access token, with its name, when it was added and when it was last used.
        </li>
        <li>
          <strong>Notifications:</strong> if you turn on instant sync on Android, the address your push app gives us and the keys used to encrypt the message. The message only
          says that it&apos;s time to sync. It holds no task content.
        </li>
        <li>
          <strong>Links and codes:</strong> short-lived records of email confirmation, password reset and device setup links.
        </li>
        <li>
          <strong>Your subscription:</strong> its status, plan and dates, the IDs Stripe uses for you and your subscription, and a record of the notices we sent you about it.
        </li>
        <li>
          <strong>If you ask us to email you when it opens in your country:</strong> your email address, that country, and when you asked and confirmed. You don&apos;t need an
          account for this, and we use it for nothing else.
        </li>
      </ul>

      <h2>IP addresses and logs</h2>
      <p>
        Our server holds your IP address in memory for a short time to stop repeated attempts, such as guessing passwords. The sync software doesn&apos;t write it to its logs. Those logs record
        events such as an error or a device connecting, with an internal account number, and we keep them for 30 days.
      </p>

      <h2>Payments</h2>
      <p>
        Velvet Tasks Sync is sold through <a href="https://link.com">Link</a>, a service of Stripe, our payment company. Link is the seller on your receipt and bank statement, and it
        handles payment, tax, receipts and payment support. We never see
        your full card number. Stripe shows us your email address and your order and payment history so that we can run your subscription.{" "}
        <a href="https://stripe.com/privacy">Stripe&apos;s privacy policy</a> covers what it does with your payment details.
      </p>

      <h2>On your device</h2>
      <p>
        The apps keep your tasks and settings on your device. The web app does this in your browser&apos;s storage, not in advertising or tracking cookies. Clearing your
        browser&apos;s data removes them from that browser.
      </p>

      <h2>Who helps us run the service</h2>
      <ul>
        <li>
          <strong>Amazon Web Services</strong> hosts the sync server and its backups in the United States, and sends our emails.
        </li>
        <li>
          <strong>Stripe and Link</strong> handle payments.
        </li>
        <li>
          <strong>Cloudflare</strong> serves our website, so it handles technical details of your visit such as your IP address.
        </li>
        <li>
          <strong>Google Workspace</strong> handles email you send to us.
        </li>
        <li>
          <strong>Your push app&apos;s server</strong>, such as ntfy, delivers sync notifications if you turn them on. You choose that app.
        </li>
        <li>
          <strong>Google ML Kit</strong> reads QR codes in the Android app. The picture stays on your device, but ML Kit sends Google technical data such as your device model,
          the app&apos;s version, an ID for that installation of the app, and how well scanning worked.{" "}
          <a href="https://developers.google.com/ml-kit/android-data-disclosure">Google lists what it collects.</a>
        </li>
      </ul>
      <p>
        We may also have to share data when the law requires it. Because your tasks are encrypted, we could only hand over what this page says we store. If Velvet Tasks moves to
        another company, your data moves with it under this policy, and we&apos;ll tell you first.
      </p>

      <h2>Why we&apos;re allowed to use this data</h2>
      <p>
        If you&apos;re in the EU or UK, the law asks us to name our reasons. We use account, device and subscription data to provide the service you signed up for. We use IP
        addresses and logs because we have a legitimate interest in keeping the service safe and working. We send notifications because you turned them on, and an email about your country because you asked for it. We keep records of
        subscription notices because consumer law requires them.
      </p>

      <h2>How long we keep it</h2>
      <ul>
        <li>
          <strong>While you have an account:</strong> your account data and encrypted tasks.
        </li>
        <li>
          <strong>When you delete your account:</strong> we delete it and its synced tasks from the live server right away, and from backups within 30 days. Copies on your own
          devices stay until you remove them.
        </li>
        <li>
          <strong>When your subscription ends:</strong> we keep your encrypted tasks for {policy.tasksDeletedAfterDays} days so that you can come back, then delete them. We email you before that. Your
          account stays until you delete it.
        </li>
        <li>
          <strong>Accounts never confirmed:</strong> removed after 7 days, unless they already hold synced tasks.
        </li>
        <li>
          <strong>Your email, if you asked to hear when it opens in your country:</strong> until we&apos;ve told you, or you remove it with the link in our email. Never
          confirmed: 7 days.
        </li>
        <li>
          <strong>A push address that isn&apos;t renewed:</strong> removed after 30 days.
        </li>
        <li>
          <strong>Payment records, and what you agreed to when you subscribed:</strong> Stripe keeps these as the law requires.
        </li>
      </ul>

      <h2>Your choices and rights</h2>
      <p>
        Wherever you live, you can ask us for a copy of your data, or to correct it, delete it, limit how we use it or stop a use you object to. You can do most of this
        yourself: export your tasks in Settings, or delete your account in Settings under Account and devices. For anything else, email <Email />. We&apos;ll answer within one
        month. If you&apos;re in the EU or UK, you can also complain to your data protection authority.
      </p>
      <p>To delete your payment details, ask <a href="https://support.link.com/topics/sold-through-link">Link</a>. That also cancels subscriptions bought through it.</p>

      <h2>Where your data is</h2>
      <p>Porple is in the United States, and so is our server.</p>

      <h2>Children</h2>
      <p>Velvet Tasks Sync isn&apos;t meant for anyone under 16. If you think a child has made an account, email us and we&apos;ll delete it.</p>

      <h2>Security</h2>
      <p>
        Connections are encrypted, tasks are encrypted end to end, and passwords are hashed. No service is perfectly secure. If a breach affects your data, we&apos;ll tell you as
        the law requires.
      </p>

      <h2>Changes and contact</h2>
      <p>If we change this policy in a way that matters, we&apos;ll email account holders before it takes effect.</p>
      <Contact />
    </Article>
  );
}
