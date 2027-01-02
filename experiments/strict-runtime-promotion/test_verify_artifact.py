import hashlib,json,pathlib,tempfile,unittest,zipfile
from verify_artifact import verify_extract
class VerifyTests(unittest.TestCase):
    def test_exact_and_reject_tamper(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=pathlib.Path(tmp)
            e={"exeName":"file.exe","exeBytes":3,"exeSha256":hashlib.sha256(b"abc").hexdigest(),"manifest":"manifest.json",
               "architecture":"PE","target":"test","nativeSha256":"a","embeddedNativeFrameSha256":"b","embeddedNativeFrameBytes":3,"compilerTemplateSha256":"c"}
            common={"workflowRun":"fake"}
            record={**e,**common}
            def archive(extra=None,wrong=False):
                z=d/"test.zip"
                with zipfile.ZipFile(z,"w") as f:
                    f.writestr("file.exe",b"xyz" if wrong else b"abc")
                    f.writestr("manifest.json",json.dumps(record))
                    if extra:f.writestr(extra,b"no")
                e["archiveBytes"]=z.stat().st_size;e["archiveSha256"]=hashlib.sha256(z.read_bytes()).hexdigest()
                return z
            z=archive()
            verify_extract("win",z,d/"good",e,common)
            self.assertEqual((d/"good/file.exe").read_bytes(),b"abc")
            with self.assertRaises(ValueError):verify_extract("win",z,d/"bad",e,{"workflowRun":"wrong"})
            z=archive("../escape")
            with self.assertRaises(ValueError):verify_extract("win",z,d/"bad2",e,common)
            self.assertFalse((d/"escape").exists())
            z=archive(wrong=True)
            with self.assertRaises(ValueError):verify_extract("win",z,d/"bad3",e,common)
            e["archiveSha256"]="0"*64
            with self.assertRaises(ValueError):verify_extract("win",z,d/"bad4",e,common)
if __name__=="__main__": unittest.main()
