import type { Metadata } from "next";
import { Article, Contact, Email } from "@/components/Article";
import { links } from "@/links";
import { policy } from "@/policy";

export const metadata: Metadata = {
  title: "Support: Velvet Tasks",
  description: "How to get help with Velvet Tasks and Velvet Tasks Sync.",
};

export default function Support() {
  return (
    <Article title="Support">
      <p>
        Email <Email /> and a person will reply, usually within two business days. Tell us which app you use (Android, web or command line) and its version, which is in Settings
        under About.
      </p>
      <p>Please never send us your password or your 24-word key. We&apos;ll never ask for them.</p>

      <h2>Common questions</h2>

      <h3>I lost my 24-word key</h3>
      <p>
        If a device is still signed in, export your tasks on it before you do anything else, then replace the key in Settings under Account and devices. If no device is signed in,
        nobody can recover the tasks, including us.
      </p>

      <h3>I forgot my password</h3>
      <p>Use the reset link on the sign-in screen. It signs every device out. You&apos;ll need your 24-word key to sign in again.</p>

      <h3>How do I cancel?</h3>
      <p>In Settings under Account and devices, through Link with the email address you paid with, or by emailing us.</p>

      <h3>What is LINK.COM on my card statement?</h3>
      <p>That&apos;s your Velvet Tasks Sync payment. Link, a service of Stripe, sells the subscription for us.</p>

      <h3>How do I get a refund?</h3>
      <p>
        Email us within {policy.refundDays} days of your first payment, or ask Link, and we&apos;ll refund it in full. The <a href={links.refunds}>refund policy</a> has the details.
      </p>

      <h3>How do I delete my account?</h3>
      <p>
        Open Settings, then Account and devices, then Delete account. If you have a subscription, that cancels it too. <a href={links.deleteAccount}>More about deleting your account</a>,
        also if you can&apos;t sign in.
      </p>

      <h3>I run my own server</h3>
      <p>
        The <a href={links.selfHost}>self-hosting guide</a> covers setup, upgrades and backups.
      </p>

      <h3>I found a bug</h3>
      <p>
        Email us, or <a href={links.issues}>open an issue on GitHub</a>.
      </p>

      <h2>Contact</h2>
      <Contact />
    </Article>
  );
}
