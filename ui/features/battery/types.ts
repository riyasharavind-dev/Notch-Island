export interface BatteryStatePayload {
  batteryPresent: boolean;
  percentage: number | null;
  acOnline: boolean;
  isCharging: boolean;
  isDischarging: boolean;
  isFullyCharged: boolean;
  batterySaver: boolean;
  lowThreshold: number | null;
  criticalThreshold: number | null;
  estimatedRemainingSeconds: number | null;
  estimatedTimeToFullSeconds: number | null;
  thresholdsError: string | null;
  powerStatusError: string | null;
}

export interface BatterySettings {
  masterEnabled: boolean;
  chargerConnected: boolean;
  lowBattery: boolean;
  criticalBattery: boolean;
  batterySaver: boolean;
  fullyCharged: boolean;
  showPercentage: boolean;
}

export type BatterySettingKey = keyof BatterySettings;

export type BatteryNotificationKind =
  | "critical"
  | "low"
  | "charger"
  | "fully-charged"
  | "battery-saver-on"
  | "battery-saver-off";

export interface ActiveBatteryNotification {
  kind: BatteryNotificationKind;
  label: string;
  percentage: number | null;
  showPercentage: boolean;
  accentColor: string;
  isCritical: boolean;
}
