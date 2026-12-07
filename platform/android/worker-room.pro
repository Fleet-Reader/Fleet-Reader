# SPDX-License-Identifier: GPL-2.0-or-later
# Room constructs WorkManager's generated database via getDeclaredConstructor().newInstance().
-keep class androidx.work.impl.WorkDatabase_Impl {
    public <init>();
}
