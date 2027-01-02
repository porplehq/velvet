import type { Metadata } from "next";
import { Article, Contact, Email } from "@/components/Article";
import { links } from "@/links";

export const metadata: Metadata = {
  title: "Delete your account: Velvet Tasks",
  description: "How to delete your Velvet Tasks account and its data, with or without the app.",
};

// Google Play links here: it has to name the app, work without the app, and say what is kept.
export default function DeleteAccount() {
  return (
    <Article title="Delete your Velvet Tasks account" live>
      <h2>In the app or your browser</h2>
      <ol>
        <li>
          Open the Velvet Tasks app, or sign in at <a href={links.app}>velvettasks.app</a>.
        </li>
        <li>Open Settings, then Account and devices.</li>
        <li>Choose Delete account and enter your password.</li>
      </ol>

      <h2>If you can&apos;t sign in</h2>
      <p>
        Email <Email /> from your account&apos;s address and ask us to delete it. Don&apos;t send your password or your 24-word key.
      </p>

      <h2>What is deleted</h2>
      <ul>
        <li>Your account, its devices and your synced tasks: from the live server right away, and from backups within 30 days.</li>
        <li>Your subscription, if you have one, is canceled. To get a payment back, see the <a href={links.refunds}>refund policy</a>.</li>
      </ul>

      <h2>What is kept</h2>
      <ul>
        <li>The tasks on your own devices, until you remove them there.</li>
        <li>Payment records, and what you agreed to when you subscribed. Stripe keeps these as the law requires.</li>
        <li>Our server&apos;s logs, for 30 days.</li>
      </ul>
      <p>
        The <a href={links.privacy}>privacy policy</a> has the details.
      </p>
      <Contact />
    </Article>
  );
}
