; Tallystone NSIS hooks (bundle.windows.nsis.installerHooks).
;
; Opening uninstall.exe, or "Uninstall" in Windows Settings, shows the app's own
; styled uninstaller (tallystone.exe --uninstall) instead of the classic wizard.
; That window then runs this uninstaller again silently. Silent (/S) and passive
; (/P) runs skip pages, so updates and scripted removals are unaffected.
; Pass /CLASSIC to get the classic wizard.

!include LogicLib.nsh
!include FileFunc.nsh

UninstPage custom un.TallystoneStyledUninstall

Function un.TallystoneStyledUninstall
  ${GetOptions} $CMDLINE "/CLASSIC" $R0
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ${GetOptions} $CMDLINE "/P" $R0
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\tallystone.exe"
    HideWindow
    Exec '"$INSTDIR\tallystone.exe" --uninstall'
    Quit
  ${EndIf}
FunctionEnd
