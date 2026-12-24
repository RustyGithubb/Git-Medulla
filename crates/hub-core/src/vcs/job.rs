//! Windows : arrête un programme avec tous ceux qu'il a lancés.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;

use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};

pub(super) struct Job(OwnedHandle);

impl Job {
    /// `None` si Windows refuse : seul le programme lui-même sera alors arrêté.
    pub(super) fn new(child: &Child) -> Option<Job> {
        // SAFETY: aucun pointeur n'est gardé par Windows, et la poignée est vérifiée avant usage.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return None;
            }
            let job = Job(OwnedHandle::from_raw_handle(handle));
            // Fermer le Hub ferme la poignée, donc arrête Git.
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&info) as u32;
            let ok = SetInformationJobObject(handle, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) != 0
                && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0;
            ok.then_some(job)
        }
    }

    pub(super) fn stop(&self) {
        // SAFETY: la poignée est valide tant que `self` existe.
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}
