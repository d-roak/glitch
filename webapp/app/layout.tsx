import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Glitch",
  description: "Build, backtest, and run trading strategies across CEXs, DEXs, and prediction markets.",
  icons: {
    icon: "https://avatars.githubusercontent.com/u/265444375",
  },
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
