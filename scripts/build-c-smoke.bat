@echo off
call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
if errorlevel 1 exit /b 1
cl /nologo /W3 /Iinclude examples\c_compile_smoke.c /link target\release\qsim_core.dll.lib /OUT:examples\c_compile_smoke.exe
exit /b %errorlevel%
